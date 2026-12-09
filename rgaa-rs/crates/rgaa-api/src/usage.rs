//! Agrégats d'usage de l'instance gérée, sans données de contenu.

use serde::Serialize;
use std::sync::Mutex;

/// Configuration explicite : le mode Souverain et la CLI restent toujours muets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageConfig {
    pub managed_instance: bool,
    pub contract_enabled: bool,
}

impl UsageConfig {
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            managed_instance: false,
            contract_enabled: false,
        }
    }

    #[must_use]
    pub const fn managed_with_contract() -> Self {
        Self {
            managed_instance: true,
            contract_enabled: true,
        }
    }

    #[must_use]
    pub const fn enabled(self) -> bool {
        self.managed_instance && self.contract_enabled
    }
}

/// Données agrégées exportables. Aucun champ ne peut contenir une page, un prompt,
/// une réponse ou un nom de compte client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct UsageAggregate {
    pub brief_count: u64,
    pub total_brief_duration_secs: u64,
    pub total_pages: u64,
    pub total_ai_cost_micros: u64,
    pub corrected_output_count: u64,
    pub cost_alert_count: u64,
}

/// Collecte en mémoire des agrégats F-USE-1.
pub struct UsageTelemetry {
    enabled: bool,
    aggregate: Mutex<UsageAggregate>,
}

impl UsageTelemetry {
    #[must_use]
    pub fn new(config: UsageConfig) -> Self {
        Self {
            enabled: config.enabled(),
            aggregate: Mutex::new(UsageAggregate::default()),
        }
    }

    /// Enregistre un brief sans accepter de donnée textuelle ou d'identifiant.
    /// `baseline_cost_micros` est le coût de référence par compte pour l'alerte NF-5.
    pub fn record_brief(
        &self,
        duration_secs: u64,
        pages: u64,
        ai_cost_micros: u64,
        corrected: bool,
        baseline_cost_micros: Option<u64>,
    ) {
        if !self.enabled {
            return;
        }
        let mut aggregate = self
            .aggregate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        aggregate.brief_count += 1;
        aggregate.total_brief_duration_secs += duration_secs;
        aggregate.total_pages += pages;
        aggregate.total_ai_cost_micros += ai_cost_micros;
        aggregate.corrected_output_count += u64::from(corrected);
        if baseline_cost_micros.is_some_and(|baseline| {
            baseline > 0 && ai_cost_micros > baseline.saturating_mul(120) / 100
        }) {
            aggregate.cost_alert_count += 1;
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> UsageAggregate {
        *self
            .aggregate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrégats_sans_contenu_et_alerte_a_vingt_pourcent() {
        let telemetry = UsageTelemetry::new(UsageConfig::managed_with_contract());
        telemetry.record_brief(12, 10, 121, true, Some(100));
        let aggregate = telemetry.snapshot();
        assert_eq!(aggregate.brief_count, 1);
        assert_eq!(aggregate.total_pages, 10);
        assert_eq!(aggregate.corrected_output_count, 1);
        assert_eq!(aggregate.cost_alert_count, 1);
        let json = serde_json::to_string(&aggregate).expect("aggregate serializes");
        for forbidden in ["page", "prompt", "response", "réponse", "client"] {
            assert!(
                !json.contains(forbidden),
                "forbidden content field: {forbidden}"
            );
        }
    }

    #[test]
    fn disabled_par_defaut_et_hors_instance_geree() {
        for config in [
            UsageConfig::disabled(),
            UsageConfig {
                managed_instance: true,
                contract_enabled: false,
            },
        ] {
            let telemetry = UsageTelemetry::new(config);
            telemetry.record_brief(1, 10, 100, true, Some(1));
            assert_eq!(telemetry.snapshot(), UsageAggregate::default());
        }
    }

    #[test]
    fn mesures_de_performance_exploitables_pour_brief_et_veille() {
        let telemetry = UsageTelemetry::new(UsageConfig::managed_with_contract());
        telemetry.record_brief(29 * 60, 10, 1_000, false, Some(1_000));
        for _ in 0..30 {
            telemetry.record_brief(60, 1, 1_000, false, Some(1_000));
        }
        let aggregate = telemetry.snapshot();
        assert_eq!(aggregate.brief_count, 31);
        assert_eq!(aggregate.total_pages, 40);
        assert!(aggregate.total_brief_duration_secs < 8 * 60 * 60);
        assert_eq!(aggregate.cost_alert_count, 0);
    }
}
