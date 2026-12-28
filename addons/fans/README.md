# Fan speed: an add-on for BatteryHub (`addons/fans`)

CPU and GPU fan speed as two readings, with icons and a hover card with a chart.
Built like `addons/ping`: it uses `../draw.rs`, `../shared.rs` and `../words.rs` of the BatteryHub repository.

Sensors: the web server of Libre Hardware Monitor (127.0.0.1:8085); `System32\nvidia-smi.exe` for an NVIDIA
card it does not tell of. No WMI (the Python version had it).

Checked: builds for `x86_64-pc-windows-gnu`; the parsing, fan choice, stop alert, reading line and the card's
bounds are tested on Linux with stand-in fonts. Not yet checked: loading into BatteryHub, how it looks on Windows,
the MSVC and ARM64 builds.

Missing: translations other than `en` and `ru` (the official add-ons have 23 languages).
Written with the help of Claude
