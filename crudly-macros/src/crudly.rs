use crate::into_row;
use heck::ToSnakeCase;
use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields};

#[derive(Clone, Copy, PartialEq, Eq)]
enum IdStrategy {
    DbAssigned,
    External,
}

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

struct IdInfo {
    id_ident: syn::Ident,
    id_ty: syn::Type,
    id_column_lit: String,
    strategy: IdStrategy,
}

struct SchemaInput {
    ident: syn::Ident,
    generics: syn::Generics,
    table_lit: String,
    /// `None` when no field is marked with `#[crudly(id)]`.
    id_info: Option<IdInfo>,
    /// Statements that append the non-id columns to `out`.
    column_fragments: Vec<TokenStream>,
    /// What the `column_fragments` need of flattened fields.
    column_preds: Vec<syn::WherePredicate>,
}

/// Where-clause tokens (possibly empty) of `generics`.
fn where_tokens(generics: &syn::Generics) -> TokenStream {
    generics
        .where_clause
        .as_ref()
        .map(|w| quote!(#w))
        .unwrap_or_default()
}

impl SchemaInput {
    fn parse(input: &DeriveInput) -> syn::Result<Self> {
        let attrs = into_row::parse_container_attrs(input)?;
        let ident = input.ident.clone();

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

        let id_info = match id_marked.as_slice() {
            [] => {
                if attrs.db_ids || attrs.external_ids {
                    return Err(syn::Error::new(
                        input.span(),
                        "`#[crudly(db_ids)]` / `#[crudly(external_ids)]` require exactly one field marked with `#[crudly(id)]`",
                    ));
                }
                None
            }
            [(field, column)] => Some(IdInfo {
                id_ident: field.ident.as_ref().unwrap().clone(),
                id_ty: field.ty.clone(),
                id_column_lit: column.clone(),
                strategy: if attrs.external_ids {
                    IdStrategy::External
                } else {
                    IdStrategy::DbAssigned
                },
            }),
            _ => {
                return Err(syn::Error::new(
                    input.span(),
                    "`#[derive(Schema)]` may only mark one field with `#[crudly(id)]`",
                ));
            }
        };

        let table_str = attrs
            .table
            .unwrap_or_else(|| pluralize_ascii_identifier_base(&ident.to_string().to_snake_case()));

        Ok(SchemaInput {
            ident,
            generics: input.generics.clone(),
            table_lit: table_str,
            id_info,
            column_fragments,
            column_preds,
        })
    }

    fn expand(&self) -> TokenStream {
        let SchemaInput {
            ident,
            generics,
            table_lit,
            id_info,
            column_fragments,
            column_preds,
        } = self;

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
            column_preds.iter().cloned().chain(self_send.clone()),
        );
        let schema_wc = where_tokens(&schema_generics);

        let no_id_wc = where_tokens(&into_row::generics_with_predicates(generics, self_send));

        // `HasId::Id: Clone + Send + Sync`, and `HasId::id` clones the id field.
        let id_wc = where_tokens(&into_row::generics_with_predicates(
            generics,
            id_info.as_ref().filter(|_| has_type_params).map(
                |IdInfo { id_ty, .. }| -> syn::WherePredicate {
                    syn::parse_quote!(
                        #id_ty: ::core::clone::Clone + ::core::marker::Send + ::core::marker::Sync
                    )
                },
            ),
        ));

        let (schema_columns_fn, id_impls) = match id_info {
            None => {
                let columns_fn = quote! {
                    fn columns() -> ::std::vec::Vec<&'static str> {
                        let mut out = ::std::vec::Vec::new();
                        #(#column_fragments)*
                        out
                    }
                };
                let extra = quote! {
                    impl #struct_impl_gen ::crudly::NoId for #ident #struct_ty_gen #no_id_wc {}
                };
                (columns_fn, extra)
            }
            Some(IdInfo {
                id_ident,
                id_ty,
                id_column_lit,
                strategy,
            }) => {
                let columns_fn = quote! {
                    fn columns() -> ::std::vec::Vec<&'static str> {
                        let mut out = ::std::vec![#id_column_lit];
                        #(#column_fragments)*
                        out
                    }
                };

                let marker_impl = match strategy {
                    IdStrategy::DbAssigned => quote! {
                        impl #struct_impl_gen ::crudly::DBAssignedId
                            for #ident #struct_ty_gen #id_wc {}
                    },
                    IdStrategy::External => quote! {
                        impl #struct_impl_gen ::crudly::ExternallyAssignedId
                            for #ident #struct_ty_gen #id_wc {}
                    },
                };

                let has_id_impl = quote! {
                    impl #struct_impl_gen ::crudly::HasId for #ident #struct_ty_gen #id_wc {
                        type Id = #id_ty;

                        fn id_column() -> &'static str {
                            #id_column_lit
                        }

                        fn id(&self) -> Self::Id {
                            self.#id_ident.clone()
                        }
                    }

                    #marker_impl
                };
                (columns_fn, has_id_impl)
            }
        };

        let schema_impl = quote! {
            impl #struct_impl_gen ::crudly::Schema for #ident #struct_ty_gen #schema_wc {
                fn table_name() -> &'static str {
                    #table_lit
                }
                #schema_columns_fn
            }
        };

        quote! {
            #schema_impl
            #id_impls
        }
    }
}

pub fn expand_derive_schema(input: DeriveInput) -> syn::Result<TokenStream> {
    Ok(SchemaInput::parse(&input)?.expand())
}
