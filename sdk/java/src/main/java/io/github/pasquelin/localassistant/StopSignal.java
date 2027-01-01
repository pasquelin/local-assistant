package io.github.pasquelin.localassistant;

import java.util.concurrent.CompletableFuture;

/** Tells that the person stopped the request: the card must close. */
public final class StopSignal {
    final CompletableFuture<Void> stopped = new CompletableFuture<>();

    public boolean isStopped() {
        return stopped.isDone();
    }

    /** Runs {@code close} when the request stops, or now if it already stopped. */
    public void onStop(Runnable close) {
        stopped.thenRun(close);
    }
}
