# Scope

**English** · [Français](../fr/scope.md)

## Purpose

Give any application a local assistant, without writing the engine again each time.

## What the assistant must do

- find an action among more than one thousand;
- read information and answer;
- change data, after approval;
- ask a question, with or without proposed answers;
- understand English and French, then other languages;
- work without a network once the models are present;
- change model with one setting.

## Outside the project

- **Writing code**: the assistant is not a developer.
- **Driving the screen** with the mouse: it uses declared actions.
- **A shared interface**: each application keeps its own components.
- **Application data**: catalogue, vocabulary and test sets stay in the application.

## How we will know it works

1. Two different applications use the same engine, without copied code.
2. A new application is added without a change in the engine.
3. The terminal gives the same answers as the application.
4. One command measures a change of model.
