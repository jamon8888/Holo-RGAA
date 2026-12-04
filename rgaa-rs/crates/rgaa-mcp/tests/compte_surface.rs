use rgaa_mcp::ToolServer;

fn has_forbidden_tool_name(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase().replace('-', "_");
    [
        "mandat",
        "mandate",
        "fin_suivi",
        "approve",
        "approb",
        "sign",
        "delete",
        "purge",
    ]
    .iter()
    .any(|forbidden| normalized.contains(forbidden))
}

#[test]
fn compte_surface_has_no_human_approval_or_signature_operations() {
    let names: Vec<String> = ToolServer::tool_router()
        .list_all()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    let forbidden: Vec<_> = names
        .iter()
        .filter(|name| has_forbidden_tool_name(name))
        .collect();
    assert!(forbidden.is_empty(), "forbidden MCP tools: {forbidden:?}");
    let sources = [
        include_str!("../src/server.rs"),
        include_str!("../src/tools/compte.rs"),
    ];
    for source in sources {
        for forbidden in ["SigningKey", "ApprovalKey", "signature_primitive"] {
            assert!(
                !source.contains(forbidden),
                "forbidden primitive {forbidden}"
            );
        }
    }
}

#[test]
fn compte_surface_rejects_forbidden_substrings_in_future_tool_names() {
    for name in ["compte_record_mandate", "compte_fin_suivi", "approve_x"] {
        assert!(
            has_forbidden_tool_name(name),
            "allowed forbidden name {name}"
        );
    }
    assert!(has_forbidden_tool_name("Compte-Fin-Suivi"));
}
