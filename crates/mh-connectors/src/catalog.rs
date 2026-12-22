use std::collections::BTreeMap;
use std::sync::LazyLock;

use mh_protocol::connectors::{CUSTOM_SERVER, Credential};
use serde::Deserialize;
use url::Url;

use crate::store::Record;
use crate::target::Target;

static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("catalog.json")).expect("the catalog is valid")
});

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    id: String,
    name: String,
    target: String,
    #[serde(default)]
    pub needs: Vec<Credential>,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    login: BTreeMap<String, String>,
}

impl Row {
    fn target(&self) -> Target {
        let (target, _) = Target::parse(&self.target).expect("catalog targets are valid");
        target
    }

    pub fn login_page(&self, mut url: Url) -> Url {
        if !self.login.is_empty() {
            url.query_pairs_mut().extend_pairs(&self.login);
        }
        url
    }
}

pub fn records() -> Vec<Record> {
    let rows = ROWS
        .iter()
        .map(|row| Record::new(&row.id, &row.name, Some(row.target())));
    rows.chain([Record::new(CUSTOM_SERVER, "Custom MCP", None)])
        .collect()
}

pub fn has(server: &str) -> bool {
    server == CUSTOM_SERVER || ROWS.iter().any(|row| row.id == server)
}

pub fn row(target: &Target) -> Option<&'static Row> {
    ROWS.iter().find(|row| row.target() == *target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_scopes_cannot_send() {
        let scopes: Vec<_> = ROWS.iter().flat_map(|row| &row.scopes).collect();
        assert!(!scopes.is_empty());
        for scope in scopes {
            for sends in ["write", "send", "compose", "modify", "mail.google.com"] {
                assert!(!scope.contains(sends), "{scope}");
            }
        }
    }

    #[test]
    fn a_row_can_add_parameters_to_its_login_page() {
        let page = "https://login.example.com/authorize?state=a%20b";
        let page_of = |id: &str| {
            let row = ROWS.iter().find(|row| row.id == id).unwrap();
            row.login_page(Url::parse(page).unwrap()).to_string()
        };
        assert_eq!(page_of("slack"), page);
        let renewable = format!("{page}&access_type=offline&prompt=consent");
        assert_eq!(page_of("gmail"), renewable);
    }

    #[test]
    fn another_account_of_a_vendor_gets_the_same_data() {
        let (second, _) = Target::parse("mcp.slack.com/mcp").unwrap();
        assert_eq!(row(&second).unwrap().id, "slack");
        let (other, _) = Target::parse("https://mcp.example.com/mcp").unwrap();
        assert!(row(&other).is_none());
    }
}
