target := "riscv32imc-unknown-none-elf"

default: firmware

firmware:
    cd firmware && cargo build --workspace --locked --release --target {{target}}

test:
    cd firmware && cargo test --workspace --locked --lib
    python3 -m unittest discover -s scripts/tools

sim:
    cd firmware && cargo run --locked --example simulator

lint:
    cd firmware && cargo fmt --all --check
    cd firmware && cargo clippy --workspace --locked --lib --tests --examples -- -D warnings
    cd firmware && cargo clippy --workspace --locked --release --target {{target}} -- -D warnings

check: lint test sim firmware

image: firmware
    cd firmware && espflash save-image --skip-update-check --chip esp32c3 --flash-size 8mb --partition-table partitions.csv --merge --skip-padding target/{{target}}/release/ai-passport target/passport.bin
    python3 scripts/tools/verify_image.py firmware/target/passport.bin

ci: check image

mic-receiver:
    uv run --project host/macos --locked python -m passport_mic --run

macos-app:
    python3 scripts/ops/build_macos.py
