use crate::into_row;
use heck::ToSnakeCase;
use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields};

fn pluralize_ascii_identifier_base(snake_singular: &str) -> String {
    if snake_singular.is_empty() {
        return snake_singular.to_string();
    }
    let w = snake_singular;
    let last = w.as_bytes()[w.len() - 1];
    let penultimate_vowel = w.len() >= 2
        && !matches!(
            w.as_bytes()[w.len() - 2],
            b'a' | b'e' | b'i' | b'o' | b'u' | b'y'
        );
    if last == b'y' && penultimate_vowel {
        format!("{}ies", &w[..w.len() - 1])
    } else if w.ends_with("ch") || w.ends_with("sh") || last == b's' || last == b'x' || last == b'z'
    {
        format!("{w}es")
    } else {
        format!("{w}s")
    }
}

/// Where-clause tokens (possibly empty) of `generics`.
fn where_tokens(generics: &syn::Generics) -> TokenStream {
    generics
        .where_clause
        .as_ref()
        .map(|w| quote!(#w))
        .unwrap_or_default()
}

pub fn expand_derive_schema(input: DeriveInput) -> syn::Result<TokenStream> {
    let attrs = into_row::parse_container_attrs(&input)?;
    let (ident, generics) = (&input.ident, &input.generics);

    let data_struct = match &input.data {
        Data::Struct(ds) => ds,
        Data::Enum(e) => {
            return Err(syn::Error::new(
                e.enum_token.span,
                "`Schema` derive is only supported on structs with named fields (not enums)",
            ));
        }
        Data::Union(u) => {
            return Err(syn::Error::new(
                u.union_token.span,
                "`Schema` derive is only supported on structs with named fields (not unions)",
            ));
        }
    };

    let fields_named = match &data_struct.fields {
        Fields::Named(n) => n,
        _ => {
            return Err(syn::Error::new(
                data_struct.fields.span(),
                "`Schema` derive requires a struct with named fields",
            ));
        }
    };

    let mut id_marked: Vec<(&syn::Field, String)> = Vec::new();
    let mut column_fragments = Vec::new();
    let mut column_preds = Vec::new();
    for field in &fields_named.named {
        let fa = into_row::parse_field_attrs(field)?;
        let sql_name = into_row::column_name_for_field(field, &fa, attrs.rename_all)?;
        column_preds.extend(into_row::has_columns_predicate_for_field(field, &fa));
        column_fragments.push(into_row::columns_tokens_for_field(field, &fa, &sql_name));
        if fa.crudly_id {
            id_marked.push((field, sql_name));
        }
    }

    let id = match id_marked.as_slice() {
        [] if attrs.db_ids || attrs.external_ids => {
            return Err(syn::Error::new(
                input.span(),
                "`#[crudly(db_ids)]` / `#[crudly(external_ids)]` require exactly one field marked with `#[crudly(id)]`",
            ));
        }
        [] => None,
        [id] => Some(id),
        _ => {
            return Err(syn::Error::new(
                input.span(),
                "`#[derive(Schema)]` may only mark one field with `#[crudly(id)]`",
            ));
        }
    };

    let table = attrs
        .table
        .unwrap_or_else(|| pluralize_ascii_identifier_base(&ident.to_string().to_snake_case()));

    let (struct_impl_gen, struct_ty_gen, _) = generics.split_for_impl();

    // The generated impls carry the bounds they need on top of the struct's own where-clause,
    // so a generic struct does not have to declare them itself. Types without type parameters
    // keep exactly the where-clause they were written with (plus the bounds on flattened
    // fields that `Schema::columns` calls into).
    let has_type_params = generics.type_params().next().is_some();

    // `Schema: Send` and `NoId: Send` are supertraits, so the impls only apply when the
    // instantiated struct is `Send`.
    let self_send: Option<syn::WherePredicate> =
        has_type_params.then(|| syn::parse_quote!(#ident #struct_ty_gen: ::core::marker::Send));

    let schema_generics = into_row::generics_with_predicates(
        generics,
        column_preds.into_iter().chain(self_send.clone()),
    );
    let schema_wc = where_tokens(&schema_generics);

    let no_id_wc = where_tokens(&into_row::generics_with_predicates(generics, self_send));

    // `HasId::Id: Clone + Send + Sync`, and `HasId::id` clones the id field.
    let id_wc = where_tokens(&into_row::generics_with_predicates(
        generics,
        id.filter(|_| has_type_params)
            .map(|(field, _)| -> syn::WherePredicate {
                let id_ty = &field.ty;
                syn::parse_quote!(
                    #id_ty: ::core::clone::Clone + ::core::marker::Send + ::core::marker::Sync
                )
            }),
    ));

    let id_impls = match id {
        None => quote! {
            impl #struct_impl_gen ::crudly::NoId for #ident #struct_ty_gen #no_id_wc {}
        },
        Some((field, column)) => {
            let (id_ident, id_ty) = (&field.ident, &field.ty);
            let marker = if attrs.external_ids {
                quote!(ExternallyAssignedId)
            } else {
                quote!(DBAssignedId)
            };
            quote! {
                impl #struct_impl_gen ::crudly::HasId for #ident #struct_ty_gen #id_wc {
                    type Id = #id_ty;

                    fn id_column() -> &'static str {
                        #column
                    }

                    fn id(&self) -> Self::Id {
                        self.#id_ident.clone()
                    }
                }

                impl #struct_impl_gen ::crudly::#marker for #ident #struct_ty_gen #id_wc {}
            }
        }
    };

    let id_column = id.map(|(_, column)| column);
    Ok(quote! {
        impl #struct_impl_gen ::crudly::Schema for #ident #struct_ty_gen #schema_wc {
            fn table_name() -> &'static str {
                #table
            }

            fn columns() -> ::std::vec::Vec<&'static str> {
                let mut out = ::std::vec![#id_column];
                #(#column_fragments)*
                out
            }
        }

        #id_impls
    })
}
