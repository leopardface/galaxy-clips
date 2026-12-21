use super::*;
use eframe::egui as eg;
use std::sync::mpsc::{self, Receiver};
enum ResultMessage {
    Found(Option<update::Release>),
    Installed,
}
pub struct Updater {
    pub auto_check: bool,
    repo: String,
    message: String,
    found: Option<update::Release>,
    task: Option<Receiver<Res<ResultMessage>>>,
    pub installing: bool,
}
impl Default for Updater {
    fn default() -> Self {
        let repo = fs::read_to_string(config_path().with_file_name("update-repository.txt"))
            .unwrap_or_else(|_| {
                option_env!("GALAXY_REPO")
                    .unwrap_or("leopardface/galaxy-clips")
                    .into()
            });
        Self {
            auto_check: fs::read_to_string(config_path().with_file_name("auto-update.txt")).map(|s| s.trim() != "off").unwrap_or(true),
            repo,
            message: String::new(),
            found: None,
            task: None,
            installing: false,
        }
    }
}
impl Updater {
    pub fn start(&mut self) {
        if self.task.is_some() {
            return;
        }
        self.found = None;
        let repo = match update::repository(&self.repo) {
            Ok(r) => r,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let path = config_path().with_file_name("update-repository.txt");
        if let Err(e) =
            fs::create_dir_all(path.parent().unwrap()).and_then(|_| fs::write(path, &repo))
        {
            self.message = err(e);
            return;
        }
        self.repo = repo.clone();
        self.message = "Checking GitHub Releases…".into();
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(update::check(&repo).map(ResultMessage::Found));
        });
    }
    pub fn poll(&mut self) -> bool {
        if let Some(Ok(r)) = self.task.as_ref().map(|r| r.try_recv()) {
            self.task = None;
            self.installing = false;
            match r {
                Ok(ResultMessage::Installed) => return true,
                Ok(ResultMessage::Found(v)) => {
                    self.message = if v.is_some() {
                        "A newer version is available."
                    } else {
                        "No newer compatible release found."
                    }
                    .into();
                    self.found = v
                }
                Err(e) => self.message = e,
            }
        }
        false
    }
    pub fn available(&self) -> bool { self.found.is_some() }
    pub fn message(&self) -> &str { &self.message }
    pub fn show(&mut self, ui: &mut eg::Ui, busy: bool) -> bool {
        let mut requested = false;
        if ui.checkbox(&mut self.auto_check, "Automatically check for updates on startup").changed() {
            let path = config_path().with_file_name("auto-update.txt");
            if let Err(e) = fs::create_dir_all(path.parent().unwrap()).and_then(|_| fs::write(&path, if self.auto_check { "on" } else { "off" })) { self.message = err(e); }
        }
                ui.label(format!("Installed   v{}", update::VERSION));
                ui.label("Public GitHub repository");
                ui.add_enabled_ui(self.task.is_none(), |ui| {
                    if ui
                        .add(
                            eg::TextEdit::singleline(&mut self.repo)
                                .desired_width(410.)
                                .hint_text("https://github.com/owner/GalaxyClips"),
                        )
                        .changed()
                    {
                        self.found = None;
                        self.message.clear()
                    }
                    ui.weak("Only install updates from a repository you trust.");
                    if ui.button("Save and check for updates").clicked() {
                        self.start()
                    }
                });
                if self.task.is_some() {
                    ui.spinner();
                }
                ui.label(&self.message);
                if let Some(r) = self.found.clone() {
                    ui.separator();
                    ui.heading(format!("v{}", r.version));
                    ui.hyperlink_to("View release on GitHub", &r.page);
                    eg::ScrollArea::vertical().max_height(145.).show(ui, |ui| {
                        ui.label(&r.notes);
                    });
                    if busy {
                        ui.label("Finish recording, saving clips and transfers before updating.");
                    } else {
                        ui.label("Replay will stop automatically. Galaxy Clips will close and reopen after setup.");
                    }
                    if ui
                        .add_enabled(
                            !busy && self.task.is_none(),
                            eg::Button::new("Download and install"),
                        )
                        .clicked()
                    {
                        requested = true;
                    }
                }

        requested
    }
    pub fn download(&mut self) {
        if self.task.is_some() { return; }
        let Some(r) = self.found.clone() else { return; };
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        self.installing = true;
        self.message = "Downloading and verifying the installer…".into();
        std::thread::spawn(move || {
            let _ = tx.send(update::install(r).map(|_| ResultMessage::Installed));
        });
    }
}
