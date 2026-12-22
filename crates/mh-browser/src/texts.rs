use mh_i18n::Text;

pub const CLOSED: Text = Text::new(
    "this agent has no browser open",
    "este agente no tiene un browser abierto",
);
pub const AGENT_IN_CONTROL: Text = Text::new(
    "the agent has control of the browser, use Take control first",
    "el agente tiene el control del browser, usa Take control primero",
);
pub const NO_PAGE_THERE: Text = Text::new(
    "there is no page in that direction",
    "no hay ninguna página en esa dirección",
);
pub const DIALOG_OPEN: Text = Text::new(
    "the page has a dialog open, answer it first",
    "la página tiene un diálogo abierto, respóndelo primero",
);
