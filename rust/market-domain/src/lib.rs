//! Portable decision logic shared by native application surfaces.

pub mod advisor;
pub mod bindings;
pub mod board;
pub mod history;
pub mod holdings;
pub mod inventory;
pub mod limits;
pub mod math;
pub mod planners;
pub mod review;
pub mod scoring;
pub mod stamp;
pub mod trade_session;
pub mod web;

pub mod dispatch;
pub mod orders;

pub mod baro;

pub mod browse;
pub mod buyers;
pub mod calendar;
pub mod js;
pub mod ledger;
pub mod listing;
pub mod meta_drift;
mod page;
pub mod rivens;
pub mod sell_filter;
pub mod tags;
pub mod tiers;
