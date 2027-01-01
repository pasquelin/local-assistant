package io.github.pasquelin.localassistant;

import java.util.List;
import java.util.stream.Collectors;

/** The models chosen in the settings are not on this computer: ask the person, then download. */
public final class MissingModelsException extends AssistantException {
    private static final long serialVersionUID = 1;

    private final transient List<Model> models;

    MissingModelsException(List<Model> models) {
        super("missing models: " + models.stream().map(Model::id).collect(Collectors.joining(", ")));
        this.models = List.copyOf(models);
    }

    public List<Model> models() {
        return models;
    }
}
