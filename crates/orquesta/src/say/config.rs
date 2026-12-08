//! What the configuration commands say (`providers`, `roles`, `templates`, `shape`, `init`,
//! `server`), one enum per command.

use orquesta_core::Locale;

/// `orquesta providers`.
#[derive(Debug, Clone, Copy)]
pub enum Providers<'a> {
    Present { name: &'a str, origin: &'a str },
    Missing { name: &'a str, fix: &'a str },
    Failed { name: &'a str, reason: &'a str },
    Disconnected { harness: &'a str },
    Responds { harness: &'a str },
    Imported { path: &'a str },
    NoOldCredential { harness: &'a str },
    Connected { harness: &'a str },
    PasteKey { provider: &'a str },
    OpenLink { link: &'a str },
    Code,
    NoLink,
}

impl Providers<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::Present { name, origin } => locale.pick(
                format!("{name:<12} present ({origin})"),
                format!(
                    "{name:<12} presente ({})",
                    match origin {
                        "environment" => "entorno",
                        "store" => "almacén",
                        other => other,
                    }
                ),
            ),
            Self::Missing { name, fix } => locale.pick(
                format!("{name:<12} missing: run `orquesta providers connect {fix}`"),
                format!("{name:<12} falta: corre `orquesta providers connect {fix}`"),
            ),
            Self::Failed { name, reason } => format!("{name:<12} error: {reason}"),
            Self::Disconnected { harness } => locale.pick(
                format!("ok: {harness} disconnected"),
                format!("ok: {harness} desconectado"),
            ),
            Self::Responds { harness } => locale.pick(
                format!("ok: {harness} responds"),
                format!("ok: {harness} responde"),
            ),
            Self::Imported { path } => locale.pick(
                format!("ok: imported into {path}"),
                format!("ok: importada en {path}"),
            ),
            Self::NoOldCredential { harness } => locale.pick(
                format!("there is no old {harness} credential on this machine"),
                format!("no hay una credencial vieja de {harness} en esta máquina"),
            ),
            Self::Connected { harness } => locale.pick(
                format!("ok: {harness} connected"),
                format!("ok: {harness} conectado"),
            ),
            Self::PasteKey { provider } => locale.pick(
                format!("paste the API key of {provider} (it is not shown while you paste it): "),
                format!("pega la API key de {provider} (no se ve mientras la pegas): "),
            ),
            Self::OpenLink { link } => locale.pick(
                format!("open this link, log in and paste the code here:\n  {link}"),
                format!("abre este enlace, inicia sesión y pega aquí el código:\n  {link}"),
            ),
            Self::Code => locale.pick("code: ", "código: ").into(),
            Self::NoLink => locale
                .pick(
                    "the login did not show a link",
                    "el login no mostró un enlace",
                )
                .into(),
        }
    }
}

/// `orquesta roles` and `orquesta templates`.
#[derive(Debug, Clone, Copy)]
pub enum Catalog<'a> {
    NoReason,
    PlaceProject,
    RootMissing { root: &'a str },
    Reason { text: &'a str },
    RoleImported { name: &'a str, target: &'a str },
    IgnoredFields { list: &'a str },
    Confirmed,
    Unconfirmed,
    TemplateConfirmed { name: &'a str, path: &'a str },
    TemplateExtracted { name: &'a str, path: &'a str },
}

impl Catalog<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::PlaceProject => locale.pick("project", "proyecto").into(),
            Self::RootMissing { root } => locale.pick(
                format!("error: root `{root}` does not exist"),
                format!("error: la raíz `{root}` no existe"),
            ),
            Self::NoReason => locale.pick("no reason", "sin motivo").into(),
            Self::Reason { text } => locale.pick(format!("reason: {text}"), format!("motivo: {text}")),
            Self::RoleImported { name, target } => locale.pick(
                format!("ok: `{name}` at {target}"),
                format!("ok: `{name}` en {target}"),
            ),
            Self::IgnoredFields { list } => locale.pick(
                format!("attention: these fields do not apply in the container: {list}"),
                format!("atención: estos campos no se aplican en el contenedor: {list}"),
            ),
            Self::Confirmed => locale.pick("confirmed", "confirmada").into(),
            Self::Unconfirmed => locale.pick("unconfirmed", "sin confirmar").into(),
            Self::TemplateConfirmed { name, path } => locale.pick(
                format!("ok: `{name}` confirmed ({path})"),
                format!("ok: `{name}` confirmada ({path})"),
            ),
            Self::TemplateExtracted { name, path } => locale.pick(
                format!("ok: `{name}` at {path}, unconfirmed; confirm it when it is approved in another project"),
                format!("ok: `{name}` en {path}, sin confirmar; confírmala cuando se apruebe en otro proyecto"),
            ),
        }
    }
}

/// `orquesta server`, `shape` and `init`.
#[derive(Debug, Clone, Copy)]
pub enum Tools<'a> {
    ServerRunning {
        socket: &'a str,
    },
    ShapeOk {
        deliverable: &'a str,
        template: &'a str,
    },
    ShapeWrong {
        deliverable: &'a str,
    },
    InitWritten {
        target: &'a str,
    },
    InitNote,
    WorkspaceProposed {
        projects: usize,
    },
    WorkspaceWritten {
        target: &'a str,
    },
    InitNotRoot {
        binary: &'a str,
    },
}

impl Tools<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::ServerRunning { socket } => locale.pick(
                format!("ok: the server is already running (socket {socket})"),
                format!("ok: el servidor ya corre (socket {socket})"),
            ),
            Self::ShapeOk { deliverable, template } => locale.pick(
                format!("ok: `{deliverable}` meets the template `{template}`"),
                format!("ok: `{deliverable}` cumple con la plantilla `{template}`"),
            ),
            Self::ShapeWrong { deliverable } => locale.pick(
                format!("wrong shape in `{deliverable}`:"),
                format!("forma incorrecta en `{deliverable}`:"),
            ),
            Self::InitWritten { target } => locale.pick(
                format!("ok: configuration at {target}; use it with `claude --settings {target}`"),
                format!("ok: configuración en {target}; úsala con `claude --settings {target}`"),
            ),
            Self::InitNote => locale
                .pick(
                    "note: the agent does not receive CLAUDE_CODE_OAUTH_TOKEN; first run `orquesta providers connect claude` yourself",
                    "note: el agente no recibe CLAUDE_CODE_OAUTH_TOKEN; antes corre tú `orquesta providers connect claude`",
                )
                .into(),
            Self::WorkspaceProposed { projects } => locale.pick(
                format!("proposal: {projects} projects; nothing was written. Run it again with --yes to write workspace.yaml"),
                format!("propuesta: {projects} proyectos; no se escribió nada. Córrelo otra vez con --yes para escribir workspace.yaml"),
            ),
            Self::WorkspaceWritten { target } => locale.pick(
                format!("ok: {target} written; open it with `orquesta ui --workspace <folder>`"),
                format!("ok: {target} escrito; ábrelo con `orquesta ui --workspace <carpeta>`"),
            ),
            Self::InitNotRoot { binary } => locale.pick(
                format!("attention: {binary} can be replaced by your user; install it owned by root (`sudo install -o root -g root -m 755 {binary} /usr/local/bin/`)"),
                format!("atención: {binary} lo puede reemplazar tu usuario; instálalo con dueño root (`sudo install -o root -g root -m 755 {binary} /usr/local/bin/`)"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanish_every_message_speaks_both_languages() {
        let p = [
            Providers::Present {
                name: "n",
                origin: "o",
            },
            Providers::Missing {
                name: "n",
                fix: "f",
            },
            Providers::Disconnected { harness: "h" },
            Providers::Responds { harness: "h" },
            Providers::Imported { path: "p" },
            Providers::NoOldCredential { harness: "h" },
            Providers::Connected { harness: "h" },
            Providers::PasteKey { provider: "p" },
            Providers::OpenLink { link: "l" },
            Providers::Code,
            Providers::NoLink,
        ]
        .map(|m| (m.text(Locale::En), m.text(Locale::Es)));
        let c = [
            Catalog::NoReason,
            Catalog::PlaceProject,
            Catalog::RootMissing { root: "r" },
            Catalog::Reason { text: "t" },
            Catalog::RoleImported {
                name: "n",
                target: "t",
            },
            Catalog::IgnoredFields { list: "l" },
            Catalog::Confirmed,
            Catalog::Unconfirmed,
            Catalog::TemplateConfirmed {
                name: "n",
                path: "p",
            },
            Catalog::TemplateExtracted {
                name: "n",
                path: "p",
            },
        ]
        .map(|m| (m.text(Locale::En), m.text(Locale::Es)));
        let t = [
            Tools::ServerRunning { socket: "s" },
            Tools::ShapeOk {
                deliverable: "d",
                template: "t",
            },
            Tools::ShapeWrong { deliverable: "d" },
            Tools::InitWritten { target: "t" },
            Tools::InitNote,
            Tools::WorkspaceProposed { projects: 1 },
            Tools::WorkspaceWritten { target: "t" },
            Tools::InitNotRoot { binary: "b" },
        ]
        .map(|m| (m.text(Locale::En), m.text(Locale::Es)));
        for (en, es) in p.into_iter().chain(c).chain(t) {
            assert!(!en.is_empty() && !es.is_empty());
            assert_ne!(en, es);
        }
    }
}
