# Java example

The assistant of the fictional library, with the [Java SDK](../../sdk/java), in a terminal.

```bash
cargo build --release
gradle -p sdk/java :example-java:run -q --console=plain
```

If a model is missing, the example shows its size and its licence, and asks before the download.
