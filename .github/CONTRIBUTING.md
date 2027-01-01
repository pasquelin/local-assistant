# Contributing

The first version was tried on macOS with Apple silicon. Trials on a Windows or Linux computer with a graphics card are very welcome. Open choices are in [decisions](../docs/en/decisions.md).

## Before you write

1. Search the [issues](https://github.com/pasquelin/local-assistant/issues).
2. Open an issue for any new behaviour. Wait for an agreement before a large change.

## Rules

- One pull request gives one result.
- Use only the fictional library in examples. No real data, no secret, no model file.
- Update the documents in English and in French. If you know only one, say it in the pull request.
- A change of search, text or model needs a measurement before and after.

## Check

```bash
node scripts/check-docs.mjs
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
cargo test --workspace
(cd sdk/typescript && npm ci && npm run build && npm test)
(cd sdk/python && python3 -m unittest discover -s tests -t .)
dotnet run --project sdk/csharp/Tests
gradle -p sdk/java build
```

The measurement needs the models: `cargo run --release -- bench tuning-en tuning-fr`.

By contributing, you accept the [MIT licence](../LICENSE) and the [code of conduct](CODE_OF_CONDUCT.md).
