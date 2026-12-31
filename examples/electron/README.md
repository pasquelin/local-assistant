# Electron example

A window with the assistant of the fictional library. The [protocol page](../../docs/en/protocol.md) explains each part.

```bash
cargo build --release
(cd sdk/typescript && npm install && npm run build)
cd examples/electron && npm install && npm start
```

If a model is missing, the window shows its size and its licence, and asks before the download.

`npm test` uses the window with the real model: a corrected card, a stop, then another request.

- `main.mjs` starts the assistant and executes the actions. The page cannot do either.
- `page.js` shows the text, the steps, the approval card and the question.
