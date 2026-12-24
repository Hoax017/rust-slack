use fast_slack_core::slack_service::{SlackConfig, probe_sections};

fn main() {
    let Some(cfg) = SlackConfig::from_env() else {
        eprintln!("Définir SLACK_XOXC et SLACK_XOXD d'abord.");
        return;
    };
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    match rt.block_on(probe_sections(cfg)) {
        Ok(shape) => println!("{shape}"),
        Err(e) => println!("Erreur: {e:#}"),
    }
}
