//! Background persistence task
//!
//! Periodically checks for dirty zone states and persists them to flash.

use embassy_time::{Duration, Timer};
use embedded_storage_async::nor_flash::{MultiwriteNorFlash, NorFlash};
use rs_matter::error::Error;
use rs_matter::persist::KvBlobStoreAccess;

use crate::config::{NUM_ZONES, PERSIST_CHECK_INTERVAL_SECS, PERSIST_RETRY_INTERVAL_SECS};
use crate::matter::zones::ZONE_STATES;

use super::flash_store::FlashKvBlobStore;
use super::types::{zone_key, PersistedZoneState};

/// Run the background persistence task
///
/// Periodically writes every zone whose setpoint or mode changed to flash.
/// Runs indefinitely.
///
/// # Arguments
/// * `kv` - Shared access to the flash store, the same one rs-matter persists
///   through. Both must go through it: two stores on one partition would
///   overwrite each other's items. Its buffer is `KV_BUF_SIZE` bytes, large
///   enough for any Matter item met while searching for a zone key.
///
/// # Write Behavior
/// - Only writes zones that have changed (dirty flag set)
/// - A change made during a write is written on the next pass
/// - A failed write is logged and retried after `PERSIST_RETRY_INTERVAL_SECS`.
///   Control loops read `ZONE_STATES`, never flash, so relays are unaffected
pub async fn run_persist_task<K>(kv: K) -> !
where
    K: KvBlobStoreAccess,
{
    log::info!(
        "Persistence task started (interval: {}s, zones: {})",
        PERSIST_CHECK_INTERVAL_SECS,
        NUM_ZONES
    );

    let mut wait_secs = PERSIST_CHECK_INTERVAL_SECS;

    loop {
        Timer::after(Duration::from_secs(wait_secs)).await;
        wait_secs = PERSIST_CHECK_INTERVAL_SECS;

        for (zone_idx, state) in ZONE_STATES.iter().enumerate() {
            let result = state.save_if_dirty(|state| {
                let persisted = PersistedZoneState::from_zone_state(state);
                kv.access(|store, buf| {
                    store.store(zone_key(zone_idx), &persisted.to_bytes(), buf)
                })?;
                log::info!(
                    "Persisted zone {} (heat: {}°C, cool: {}°C, mode: {})",
                    zone_idx,
                    persisted.heating_setpoint as f32 / 100.0,
                    persisted.cooling_setpoint as f32 / 100.0,
                    persisted.system_mode
                );
                Ok::<(), Error>(())
            });

            if let Err(e) = result {
                // Still dirty. Wait longer before retrying, so failing flash is
                // not hammered with erases and writes every few seconds.
                log::error!("Failed to persist zone {}: {:?}", zone_idx, e);
                wait_secs = PERSIST_RETRY_INTERVAL_SECS;
            }
        }
    }
}

/// Load persisted state for all zones on startup
///
/// # Arguments
/// * `store` - Mutable reference to the flash store
///
/// # Behavior
/// - Loads each zone's persisted state and applies to ZONE_STATES
/// - Logs success/failure for each zone
/// - Continues on errors (zones keep defaults)
/// - Clears dirty flags after loading
pub async fn load_all_zones<F>(store: &mut FlashKvBlobStore<F>)
where
    F: NorFlash + MultiwriteNorFlash,
{
    log::info!("Loading persisted zone states...");

    for zone_idx in 0..NUM_ZONES {
        match store.load_zone(zone_idx).await {
            Ok(Some(persisted)) => {
                let state = &ZONE_STATES[zone_idx];
                persisted.apply_to_zone_state(state);
                log::info!(
                    "Zone {}: restored (heat: {}°C, cool: {}°C, mode: {})",
                    zone_idx,
                    persisted.heating_setpoint as f32 / 100.0,
                    persisted.cooling_setpoint as f32 / 100.0,
                    persisted.system_mode
                );
            }
            Ok(None) => {
                log::info!("Zone {}: no persisted state, using defaults", zone_idx);
            }
            Err(e) => {
                log::warn!(
                    "Zone {}: failed to load ({:?}), using defaults",
                    zone_idx,
                    e
                );
            }
        }
    }
}
