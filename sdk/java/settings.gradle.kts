pluginManagement {
    repositories {
        gradlePluginPortal()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositories { mavenCentral() }
}

rootProject.name = "local-assistant"

include("example-java", "example-kotlin")
project(":example-java").projectDir = file("../../examples/java")
project(":example-kotlin").projectDir = file("../../examples/kotlin")
