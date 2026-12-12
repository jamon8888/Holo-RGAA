use std::path::PathBuf;

pub async fn audit(
    url: Option<String>,
    output: Option<PathBuf>,
    domains: Vec<rgaa_core::AuditDomain>,
) -> anyhow::Result<()> {
    // The installed `rgaa` binary lives in this crate, not in rgaa-cli, so the
    // CLI gate must be applied here too or the tier restriction is bypassed.
    let gate = rgaa_cli::license::gate_from_env();
    if let Some(warning) =
        rgaa_cli::license::admit(&gate, rgaa_license::Feature::FullAudit, chrono::Utc::now())
            .map_err(anyhow::Error::new)?
    {
        eprintln!("{warning}");
    }

    let url = url.ok_or_else(|| anyhow::anyhow!("URL required: rgaa audit <URL>"))?;

    println!("Starting RGAA audit for {}", url);
    println!("(Browser CDP + agentic evaluation — this may take a few minutes)\n");

    let config = rgaa_core::CrawlConfig {
        max_pages: 10,
        max_depth: 3,
        respect_robots: true,
        sample_mode: false,
        audit_type: rgaa_core::AuditType::Complet,
        domains,
    };

    let orchestrator = rgaa_orchestrator::pipeline::Orchestrator::new();

    let result = orchestrator
        .run(&url, &config)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    if let Some(path) = output {
        crate::tui::export::export(&result, &path)
            .map_err(|e| anyhow::anyhow!("export failed: {e}"))?;
        println!("Exported to {}", path.display());
    } else {
        print_result_summary(&result);
    }

    Ok(())
}

pub async fn config_show() -> anyhow::Result<()> {
    // The LLM route is whatever an audit would actually resolve from the
    // environment (and the `.env` loaded at startup), not the stored keyring
    // entry — printing the latter would describe a configuration no audit
    // uses.
    match rgaa_core::LlmSettings::from_env() {
        Ok(llm) => {
            println!("Provider: {}", llm.provider.name);
            println!("Base URL: {}", llm.base_url);
            println!(
                "API Key: {}",
                if llm.api_key.is_empty() {
                    "(none needed)"
                } else {
                    "*** (set)"
                }
            );
            println!("Model: {}", llm.model);
            if llm.model_tactical != llm.model {
                println!("  tactical:  {}", llm.model_tactical);
            }
            if llm.model_reasoning != llm.model {
                println!("  reasoning: {}", llm.model_reasoning);
            }
            println!("Timeout: {}s", llm.timeout.as_secs());
        }
        Err(e) => {
            println!("LLM: not configured ({e})");
            println!("Copy .env.example to .env and set RGAA_LLM_* to fix this.");
        }
    }

    let stored_key = crate::keyring::get_api_key().ok().flatten();
    if stored_key.is_some() {
        println!("Keyring: a MyIA key is stored (audits use MYIA_API_KEY from the environment)");
    } else if crate::keyring::get_legacy_holo3_api_key()
        .ok()
        .flatten()
        .is_some()
    {
        println!("Keyring: a legacy Holo3 key is stored; it is not used for MyIA");
    }
    println!("{}", crate::licence::config_row_from_env());
    println!("Storage: ~/.rgaa/audits.db");

    Ok(())
}

pub async fn config_set_api_key(key: String) -> anyhow::Result<()> {
    crate::keyring::store_api_key(&key)?;
    println!("API key stored securely.");
    Ok(())
}

pub async fn config_set_base_url(url: String) -> anyhow::Result<()> {
    crate::keyring::store_base_url(&url)?;
    println!("Base URL saved.");
    Ok(())
}

pub async fn install() -> anyhow::Result<()> {
    println!("`rgaa install` does not install anything itself.");
    println!("Installation is handled by install.sh, which sets up the binaries,");
    println!("the Obscura browser, the Claude Code plugin and the MCP config:");
    println!();
    println!(
        "  curl -sSL https://raw.githubusercontent.com/jamon8888/Holo-RGAA/master/install.sh | bash"
    );
    println!();
    println!("Add `-s -- --build` to build from source, or `-s -- --uninstall` to remove it.");
    Ok(())
}

pub async fn history(limit: usize) -> anyhow::Result<()> {
    let storage = crate::storage::storage()
        .await
        .map_err(|e| anyhow::anyhow!("failed to open database: {e}"))?;
    let audits = storage
        .list_audits(limit, 0)
        .map_err(|e| anyhow::anyhow!("failed to list audits: {e}"))?;

    if audits.is_empty() {
        println!("No audits found. Run `rgaa audit <URL>` first.");
        return Ok(());
    }

    println!("{:<38} {:>8}  Date", "URL", "Score");
    println!("{}", "-".repeat(60));
    for audit in audits {
        println!(
            "{:<38} {:>7.1}%  {}",
            &audit.url[..audit.url.len().min(38)],
            audit.taux_global,
            audit.id.split('-').next().unwrap_or(&audit.id)
        );
    }

    Ok(())
}

fn print_result_summary(result: &rgaa_core::AuditResult) {
    let taux = result.taux_global;
    let label = if taux >= 80.0 {
        "Conforme"
    } else if taux >= 50.0 {
        "Partiellement conforme"
    } else {
        "Non conforme"
    };
    let color = if taux >= 80.0 {
        "32"
    } else if taux >= 50.0 {
        "33"
    } else {
        "31"
    };

    println!();
    println!("  ╔══════════════════════════════════════╗");
    println!("  ║         RGAA AUDIT RESULTS           ║");
    println!("  ╚══════════════════════════════════════╝");
    println!();
    println!("  URL:     {}", result.url);
    println!("  Score:   \x1b[{}m{:.1}%\x1b[0m ({})", color, taux, label);
    println!(
        "  Passed:  {}  Failed: {}  N/A: {}",
        result.passed, result.failed, result.na
    );
    println!();

    let ia_criteria = rgaa_core::RgaaCriteria::ia_assiste();
    let partial = rgaa_core::RgaaCriteria::partiellement_automatique();
    let det_count = rgaa_core::RgaaCriteria::all()
        .len()
        .saturating_sub(ia_criteria.len() + partial.len());
    println!("  {} deterministic criteria", det_count);
    println!("  {} IA-Assistee criteria (agentic)", ia_criteria.len());
    println!("  {} partially automatable criteria", partial.len());

    if let Some(page) = result.pages.first() {
        let fail_count = page
            .criteria
            .iter()
            .filter(|r| r.status == rgaa_core::CriterionStatus::Fail)
            .count();
        if fail_count > 0 {
            println!();
            println!("  Top failures:");
            for r in page
                .criteria
                .iter()
                .filter(|r| r.status == rgaa_core::CriterionStatus::Fail)
                .take(5)
            {
                println!("    [{}] {}", r.criterion_id, r.title);
            }
        }
    }

    println!();
    println!("  Full report: use --export report.html");
}
