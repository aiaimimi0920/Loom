use super::*;
use std::collections::VecDeque;

fn select_mcp(
    id: &str,
    requirement: &VersionReq,
    page: impl FnMut(Option<&str>) -> Result<Value>,
) -> Result<Candidate> {
    select(DependencyKind::Mcp, id, requirement, page)
}

const ID: &str = "neuro.official/search";

fn row(version: &str, hash: &str) -> Value {
    json!({
        "id": Uuid::new_v4().to_string(), "kind":"mcp", "sha256":hash.repeat(64),
        "loomPackage": {"qualifiedId":ID, "version":version, "signed":false},
    })
}

#[test]
fn asset_library_dependency_catalog_selects_semver_across_empty_pages() {
    let first = Uuid::new_v4().to_string();
    let second = Uuid::new_v4().to_string();
    let best = row("1.10.0", "b");
    let mut pages = VecDeque::from([
        (
            None,
            json!({"items":[row("1.9.0", "a")], "nextAfter":first}),
        ),
        (Some(first), json!({"items":[], "nextAfter":second})),
        (
            Some(second),
            json!({"items":[row("2.0.0", "0"), best], "nextAfter":null}),
        ),
    ]);
    let selected = select_mcp(ID, &VersionReq::parse("^1").unwrap(), |cursor| {
        let (expected, page) = pages.pop_front().unwrap();
        assert_eq!(cursor, expected.as_deref());
        Ok(page)
    })
    .unwrap();
    assert!(pages.is_empty());
    assert_eq!(selected.version, Version::new(1, 10, 0));
    assert_eq!(selected.publication.to_string(), best["id"]);
    assert_eq!(selected.sha256, "b".repeat(64));
}

#[test]
fn asset_library_dependency_catalog_rejects_bad_identity_ambiguity_and_page_loops() {
    let mut wrong = row("1.0.0", "b");
    wrong["loomPackage"]["qualifiedId"] = json!("impostor/search");
    let cursor = Uuid::new_v4().to_string();
    for (response, code) in [
        (
            json!({"items":[wrong], "nextAfter":null}),
            "asset_library_dependency_catalog_invalid",
        ),
        (
            json!({"items":[row("1.0.0", "a"), row("1.0.0", "b")], "nextAfter":null}),
            "asset_library_dependency_version_ambiguous",
        ),
        (
            json!({"items":[], "nextAfter":cursor}),
            "asset_library_dependency_catalog_invalid",
        ),
        (
            json!({"items":[row("2.0.0", "b")], "nextAfter":null}),
            "asset_library_dependency_unavailable",
        ),
    ] {
        let outcome = select_mcp(ID, &VersionReq::parse("^1").unwrap(), |_| {
            Ok(response.clone())
        });
        assert_eq!(outcome.err().unwrap().code, code);
    }

    let mut called = 0;
    let outcome = select_mcp(ID, &VersionReq::STAR, |_| {
        called += 1;
        Ok(json!({"items":[], "nextAfter":Uuid::new_v4().to_string()}))
    });
    assert_eq!(called, MAX_PAGES);
    assert_eq!(
        outcome.err().unwrap().code,
        "asset_library_dependency_catalog_budget"
    );
}
#[test]
fn asset_library_stock_release_requires_the_exact_pinned_mcp_identity_and_version() {
    assert!(stock_runtime_release(
        DependencyKind::Mcp,
        OFFICIAL_STOCK_MCP,
        &VersionReq::parse("=2.9.0").unwrap()
    ));
    for (kind, id, range) in [
        (DependencyKind::Mcp, "other.publisher/stock-api", "=2.9.0"),
        (DependencyKind::Mcp, OFFICIAL_STOCK_MCP, ">=2.9.0"),
        (DependencyKind::Mcp, OFFICIAL_STOCK_MCP, "=2.9.1"),
        (DependencyKind::Art, OFFICIAL_STOCK_MCP, "=2.9.0"),
    ] {
        assert!(!stock_runtime_release(
            kind,
            id,
            &VersionReq::parse(range).unwrap()
        ));
    }
}
