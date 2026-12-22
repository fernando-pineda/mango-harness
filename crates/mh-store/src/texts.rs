use mh_i18n::Text;

pub const LANGUAGE: Text = Text::new(
    "the language must be en or es",
    "el idioma debe ser en o es",
);
pub const AUTO_UPDATE: Text = Text::new(
    "auto-update is always on",
    "el auto-update siempre está activo",
);
pub const UNIFIED_SYNC: Text = Text::new(
    "sync between devices is always on",
    "la sincronización entre dispositivos siempre está activa",
);
pub const NO_NAME: Text = Text::new("the name is missing", "falta el nombre");
pub const NO_PROVIDER: Text = Text::new("the provider is missing", "falta el proveedor");
pub const NO_EXPRESSION: Text = Text::new(
    "the avatar has no expression",
    "falta la expresión del avatar",
);
pub const NO_SHAPE: Text = Text::new("the avatar has no shape", "falta la silueta del avatar");
pub const NO_COLOR: Text = Text::new("the avatar has no color", "falta el color del avatar");
pub const NO_LEARNING_PROVIDER: Text = Text::new(
    "self-learning has no provider",
    "falta el proveedor del autoaprendizaje",
);
pub const NO_LEARNING_MODEL: Text = Text::new(
    "self-learning has no model",
    "falta el modelo del autoaprendizaje",
);
pub const PROJECT_TAG: Text = Text::new(
    "a project tag only takes plain letters, digits, hyphens, underscores and dots",
    "la etiqueta del proyecto solo admite letras sin acento, números, guiones, guiones bajos y puntos",
);
pub const NO_PROJECT_NAME: Text =
    Text::new("the project has no name", "falta el nombre del proyecto");
pub const PROJECT_PATH: Text = Text::new(
    "the project folder must be absolute or start with ~/",
    "la ruta del proyecto debe ser absoluta o empezar con ~/",
);
pub const NO_FOLDER: Text = Text::new(
    "there is no folder at that path on the computer where the daemon runs",
    "no hay una carpeta en esa ruta en la computadora donde corre el daemon",
);
pub const NO_PROJECT: Text = Text::new("that project does not exist", "no existe ese proyecto");
pub const AGENT_ID: Text = Text::new(
    "an agent id only takes plain letters, digits, hyphens and underscores",
    "el id del agente solo admite letras sin acento, números, guiones y guiones bajos",
);
pub const NO_AGENT: Text = Text::new("that agent does not exist", "no existe ese agente");
pub const NO_DEVICE: Text = Text::new("that device does not exist", "no existe ese dispositivo");
pub const NO_SKILL_PATH: Text = Text::new(
    "the path of the skill is missing",
    "falta la ruta de la skill",
);
pub const COMPACT_THRESHOLD: Text = Text::new(
    "the auto-compaction threshold must be between 70 and 90%",
    "el umbral de auto-compactación debe estar entre 70 y 90%",
);
pub const HOME_URL: Text = Text::new(
    "the home page must be an http or https address",
    "la página de inicio debe ser una dirección http o https",
);
pub const INTERRUPTED: Text = Text::new(
    "the daemon stopped before it finished, check whether the change was made",
    "el daemon se detuvo antes de terminar, revisa si el cambio quedó hecho",
);
