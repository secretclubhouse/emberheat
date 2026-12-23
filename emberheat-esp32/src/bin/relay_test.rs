#![no_std]
#![no_main]

//! Carrier board relay test
//!
//! Switches the seven zone relays one at a time, on command over the C6
//! board's UART port (115200 baud). Every relay is OFF at start and stays OFF
//! until asked. For bench use only: zone wires must be disconnected.
//!
//! Commands (single characters):
//! - `1`-`7`: that relay ON, all others OFF
//! - `0`: all relays OFF
//! - `?`: report the state of every relay pin
//!
//! A relay left ON is turned OFF after `MAX_ON`, so a lost connection cannot
//! leave one closed.
//!
//! Build and flash: `make flash-relay-test`

extern crate alloc;

use esp_backtrace as _;
// Never started; the library's radio code needs its symbols to link.
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::time::{Duration, Instant};
use esp_hal::uart::{Config as UartConfig, UartRx};
use esp_println::println;
use esp_rtos as _;

// ESP-IDF bootloader app descriptor - required for espflash
esp_bootloader_esp_idf::esp_app_desc!();

// Links the library's panic hooks (failsafe.rs): relays OFF, then restart.
use emberheat_esp32::failsafe::force_relays_off;

/// Relay GPIOs for zones 1-7 (carrier board README, Wiring)
const RELAY_GPIOS: [u8; 7] = [0, 1, 2, 3, 10, 11, 22];

/// Longest a relay stays ON without a new command
const MAX_ON: Duration = Duration::from_secs(120);

fn all_off(relays: &mut [Output<'static>; 7]) {
    for relay in relays.iter_mut() {
        relay.set_high(); // Active-low: HIGH = OFF
    }
}

fn report(relays: &[Output<'static>; 7]) {
    for (i, relay) in relays.iter().enumerate() {
        let state = if relay.is_set_low() { "ON" } else { "off" };
        println!("zone {} GPIO{}: {}", i + 1, RELAY_GPIOS[i], state);
    }
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());

    // Relays OFF before anything else.
    let cfg = OutputConfig::default();
    let mut relays = [
        Output::new(p.GPIO0, Level::High, cfg),
        Output::new(p.GPIO1, Level::High, cfg),
        Output::new(p.GPIO2, Level::High, cfg),
        Output::new(p.GPIO3, Level::High, cfg),
        Output::new(p.GPIO10, Level::High, cfg),
        Output::new(p.GPIO11, Level::High, cfg),
        Output::new(p.GPIO22, Level::High, cfg),
    ];

    let mut rx = match UartRx::new(p.UART0, UartConfig::default()) {
        Ok(rx) => rx.with_rx(p.GPIO17),
        Err(e) => {
            force_relays_off();
            panic!("UART setup failed: {:?}", e);
        }
    };

    println!("RELAY TEST ready, all relays off");

    let mut on_since: Option<Instant> = None;
    let mut byte = [0u8; 1];
    loop {
        if let Some(t) = on_since {
            if t.elapsed() > MAX_ON {
                all_off(&mut relays);
                on_since = None;
                println!("timeout, all off");
            }
        }
        if !matches!(rx.read_buffered(&mut byte), Ok(1)) {
            continue;
        }
        match byte[0] {
            b'0' => {
                all_off(&mut relays);
                on_since = None;
                println!("all off");
            }
            c @ b'1'..=b'7' => {
                all_off(&mut relays);
                let i = (c - b'1') as usize;
                relays[i].set_low();
                on_since = Some(Instant::now());
                println!("zone {} ON (GPIO{})", i + 1, RELAY_GPIOS[i]);
            }
            b'?' => report(&relays),
            _ => {}
        }
    }
}
