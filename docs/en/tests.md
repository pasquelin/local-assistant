# Tests and training

**English** · [Français](../fr/tests.md)

## Three kinds of tests

| Test | Real model | When |
|---|---|---|
| Code tests | No | At each change |
| Choice bench | Yes | Before a change of search, text or model |
| Conversation bench | Yes | Before a release |

- **Choice bench**: a request and its correct actions. It measures whether the assistant takes the right one.
- **Conversation bench**: a complete scenario on the example application. It measures the result, the questions and the approvals.

Code tests use a **false model**: it gives answers written in advance, errors included. Online services are replaced by recorded exchanges, without any secret.

These cases always have a test: a call cut before its end, a repeated call, an empty answer, a request stopped during an approval, and a start of conversation that does not change.

## Test sets

| Use | Purpose |
|---|---|
| Tuning | Improve the engine |
| Held-out | Measure only. Never tune the engine on it |

Without this separation, a good score only proves that the engine knows the answers.
Each language has its own sets. The sets of an application stay in its own repository.

## What each measurement writes

Accuracy, presence of the right action in the list, median time, 95th percentile time, memory, models and settings.
Time is measured on an idle computer.

## Training a model

Training is possible, but comes last:

1. measure the original model;
2. correct what does not need training: action cards, vocabulary, number of choices;
3. collect reviewed examples, from the tuning sets only;
4. train a small addition (LoRA), without changing the original model;
5. keep it only if the held-out sets improve.

**Limit**: a model trained on the actions of one application can become worse on another. It is better to train the way to search, to ask and to act.
