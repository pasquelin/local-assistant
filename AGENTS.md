# AGENTS.md — local-assistant

A generic, reusable local assistant. Read `docs/en/architecture.md` and `docs/en/decisions.md` before any change.

## Rules

- Never write the data, the actions, the rules or the name of a real application, in code, documents or examples. Use the fictional library.
- Never settle an "open" decision of `docs/en/decisions.md`. Ask the maintainer.
- When a decision is made, move its line to "Made", in the same change.
- Never tune the engine on a held-out set (`docs/en/tests.md`).
- Never commit a secret, a model file or real data.
- Keep the rules of `docs/en/security.md`. Doubt means no.
- Update the documents in English **and** French in the same change as the code.
- Search for what exists before you create. Never write the same role twice.

## Code

- Engine and model manager: Rust. No `unwrap` or `panic` outside tests. Every `unsafe` has a one-line reason.
- TypeScript SDK: strict. `any`, `as const` and `@ts-ignore` are forbidden. Write `type`, never `interface`.
- Write a comment only for a reason that is not obvious.

## Checks

- `node scripts/check-docs.mjs`: links, and one page per language.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- First `cargo build --workspace`: the tests of the SDKs use its programs.
- In `sdk/typescript`: `npm run build`, then `npm test`.
- In `sdk/python`: `python3 -m unittest discover -s tests -t .` and `mypy`.
- C#: `dotnet run --project sdk/csharp/Tests`, then `dotnet build examples/csharp`.
- Java and Kotlin: `gradle -p sdk/java build`.
- In `examples/electron`: `npm test` after a change of the SDK, the protocol or the example (needs the models).
- A new SDK passes every case of `sdk/conformity`, has its other tests in its own folder, and comes with a small application in `examples/` with the fictional library.
- Before a change of search, text or model: `cargo run --release -- bench tuning-en tuning-fr`.

## Style

- Short sentences, active voice, one idea per sentence, result first.
- Say clearly what exists and what is proposed.
