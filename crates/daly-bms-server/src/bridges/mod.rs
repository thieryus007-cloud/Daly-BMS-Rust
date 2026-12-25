//! Bridges vers les services externes (MQTT, Alertes, bilan quotidien Telegram).

pub mod mqtt;
pub mod alerts;
pub mod alert_rules;
pub mod alert_besoins;
pub mod alert_simulation;
pub mod alert_routing;
pub mod alerts_promql;
pub mod daily_report;
