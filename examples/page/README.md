# Web page example

The same assistant as in the [Electron example](../electron), in a web page. The page executes the actions itself.

```bash
cargo build --release
(cd sdk/typescript && npm install && npm run build)
node examples/page/server.mjs
```

In another terminal, start the assistant for this page, then open the link that it gives:

```bash
target/release/local-assistant page http://127.0.0.1:8080/
```

- `server.mjs` gives the files of the page, with a strict policy for its scripts.
- `assistant.js` joins the assistant and executes the actions. The interface comes from the Electron example.
- `npm run test:page`, in `examples/electron`, uses the page with the real model.
