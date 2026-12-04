use rgaa_mcp::ToolServer;

#[test]
fn compte_surface_has_no_human_approval_or_signature_operations() {
    let names: Vec<String> = ToolServer::tool_router()
        .list_all()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    for forbidden in ["mandat", "fin-suivi", "approve", "approve_mandate"] {
        assert!(
            !names.iter().any(|name| name == forbidden),
            "forbidden MCP tool {forbidden}"
        );
    }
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
