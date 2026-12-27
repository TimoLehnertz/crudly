//! `Schema` can be derived alone and then reads the `#[sqlx(...)]` attributes too.

use crudly::Schema;

#[derive(Schema)]
#[sqlx(rename_all = "camelCase")]
#[allow(dead_code)]
struct Person {
    full_name: String,
    #[sqlx(rename = "born")]
    birthday: String,
}

#[test]
fn schema_reads_sqlx_attributes() {
    assert_eq!(Person::columns(), vec!["fullName", "born"]);
}
