use super::super::*;

impl AppState {
    pub(super) fn handle_open_update_page(&mut self) {
        if let Some(release) = &self.update_available {
            self.pending_update_open = Some(release.url().to_owned());
            self.set_message("Opening the latest release…", self.now);
        }
    }

    pub(super) fn handle_accept_suspicious(&mut self) {
        if self.suspicious.is_some() {
            self.accept_suspicious = true;
            self.set_message("Accepting suspicious result…", self.now);
        } else {
            self.set_message("No suspicious result to accept", self.now);
        }
    }

    pub(super) fn handle_select_snapshot(&mut self, id: i64) {
        self.pending_snapshot = Some(id);
        self.set_message(format!("Loading snapshot {id}…"), self.now);
    }

    pub(super) fn handle_exit_snapshot(&mut self) {
        self.exit_snapshot();
    }

    pub(super) fn handle_set_game(&mut self, game: Game) {
        if self.game == game {
            self.set_message(format!("Already showing {}", game.as_str()), self.now);
        } else if self.syncing {
            self.set_message("Wait for the current sync to finish", self.now);
        } else {
            self.pending_game = Some(game);
            self.set_message(
                format!("Switching to {}…", game.as_str().to_uppercase()),
                self.now,
            );
        }
    }

    pub(super) fn handle_open_session_prompt(&mut self) {
        // The Wealthy Exile browser prompt is archived; only the official source is live.
        self.set_message(
            "Run `wealthytui auth oauth login` to sign in to Path of Exile",
            self.now,
        );
    }

    pub(super) fn handle_sync(&mut self) {
        if self.is_historical() {
            self.set_message("Sync is disabled while viewing a snapshot", self.now);
        } else if self.syncing {
            self.set_message("A sync is already running", self.now);
        } else {
            let site_sync = self.is_live() && self.site_sync;
            match self.sync_throttle.check_read(self.now) {
                Err(error) => self.set_message(error.status_text(), self.now),
                Ok(()) => {
                    if site_sync {
                        if let Err(error) = self.sync_throttle.check_post(self.now) {
                            let message = match error {
                                SyncError::ThrottledLocal { wait } => {
                                    format!("Next site sync in {wait}s")
                                }
                                other => other.status_text(),
                            };
                            self.set_message(message, self.now);
                            return;
                        }
                        // Record the write before starting; the site's own server enforces
                        // its full cooldown as well.
                        self.sync_throttle.record_post(self.now);
                    }
                    self.pending_sync = true;
                    self.syncing = true;
                    self.status_error = None;
                    let message = if site_sync {
                        "Triggering a stash sync…"
                    } else if self.is_live() {
                        "Reading the stash…"
                    } else {
                        "Syncing…"
                    };
                    self.set_message(message, self.now);
                }
            }
        }
    }
}
