//! Serialize remote commands in arrival order. Only the desktop adapter
//! touches live song objects. JSON encoding happens outside its locks.
use super::{Event, Kind, Listener, Notice, Reply, desktop::Host, types::Added};
use crate::{
    browser, image,
    logging::{
        self,
        types::{Level, System},
    },
    settings, web,
    web::types::{Get, List, Operation},
};

fn log(level: Level, message: &str) {
    logging::record(System::WebServer, level, message.as_bytes());
}

impl Listener {
    pub(super) fn dispatch(&self, host: &mut Host) {
        loop {
            let mut event = self.receive();
            if event.kind == Kind::Closed {
                return;
            }
            // A request owns its reply. Discard any partial sort on panic
            // and never retry a playlist edit that may already have applied.
            let result =
                crate::cli::catch_task(std::panic::AssertUnwindSafe(|| event.handle(host)))
                    .unwrap_or_else(|error| {
                        host.view = browser::WebView::default();
                        Err(error.into())
                    });
            if let Err(error) = result {
                log(Level::Error, &format!("Request failed: {error}"));
                event
                    .reply
                    .text(500, "INTERNAL ERROR: Unknown Exception".into());
            }
        }
    }
}

impl Event {
    fn handle(&mut self, host: &mut Host) -> crate::graph::AssetResult<()> {
        match self.kind {
            Kind::Starting => log(Level::Notice, &self.path),
            Kind::Ready => {
                let setting = settings::desktop_settings().setting("game/webserver_url");
                let value = setting.get();
                let url = std::str::from_utf8(value.text().unwrap_or_default())?;
                host.notify(Notice::ready(&self.path, url));
            }
            Kind::Error => {
                log(Level::Error, &self.path);
                host.notify(Notice::status(std::mem::take(&mut self.path)));
            }
            Kind::Get => self.get(host)?,
            Kind::Post => self.post(host)?,
            _ => {}
        }
        Ok(())
    }

    fn get(&mut self, host: &mut Host) -> crate::graph::AssetResult<()> {
        let path = self.path.as_str();
        let sep = if self.query.is_empty() { "" } else { "?" };
        log(
            Level::Debug,
            &format!("RequestHandler GET request, path={path}{sep}{}", self.query),
        );
        match web::get(path) {
            Get::Library => {
                self.reply.json(host.browse(
                    List::Library,
                    "",
                    &browser::web_order(&self.query),
                )?);
            }
            Get::Playlist => self
                .reply
                .json(web::songs(List::Playlist, &host.playlist())?),
            Get::Language => self.reply.json(web::translations(host.language()?)?),
            Get::Timeout => self
                .reply
                .text(200, settings::playlist_timeout().to_string()),
            Get::Index => self.reply.asset(host, "index.html"),
            _ => self.reply.asset(host, path),
        }
        Ok(())
    }

    fn post(&mut self, host: &mut Host) -> crate::graph::AssetResult<()> {
        log(
            Level::Debug,
            &format!("RequestHandler POST request, path={}", self.path),
        );
        let cmd = web::post(&self.path, &self.body, host.queue.size());
        match cmd.operation {
            Operation::Search => {
                self.reply
                    .json(host.browse(List::Search, &cmd.query, &browser::web_order(""))?);
                return Ok(());
            }
            Operation::Add => {
                if !self.reply.added(&cmd.song, host.add(&cmd.song)) {
                    return Ok(());
                }
            }
            Operation::Remove | Operation::Move => {
                let index = cmd.index as usize;
                let applied = if cmd.operation == Operation::Remove {
                    host.queue.remove_at(index, cmd.entry_id)
                } else {
                    host.queue
                        .move_from(index, cmd.position as usize, cmd.entry_id)
                };
                if !applied {
                    self.reply
                        .text(409, "Playlist changed. Refresh and retry.".into());
                    return Ok(());
                }
            }
            _ => {
                self.reply.text(cmd.status, cmd.message);
                return Ok(());
            }
        }
        host.queue.notify_edit();
        self.reply.text(cmd.status, cmd.message);
        Ok(())
    }
}

impl Reply {
    fn added(&mut self, song: &crate::web::types::Song, result: Added) -> bool {
        if result == Added::Queued {
            return true;
        }
        self.text(404, song.unavailable(result == Added::Broken));
        false
    }

    fn asset(&mut self, host: &mut Host, path: &str) {
        match host.asset(path) {
            Ok(file) => {
                let mime = match web::mime(path) {
                    "" => image::mime(image::identify(path.as_bytes())),
                    value => value,
                };
                self.file(&file, mime);
            }
            Err(error) => {
                log(
                    Level::Error,
                    &format!("HandleFile() File Not Found. {error}"),
                );
                self.text(404, format!("INTERNAL ERROR, MISSING FILE: {error}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{http::Content, web::types::Song};
    use tokio::sync::oneshot;

    #[test]
    fn only_a_successful_add_continues_to_the_playlist_notification() {
        let song = Song {
            title: "Title".into(),
            artist: "Artist".into(),
            ..Default::default()
        };
        for result in [Added::Missing, Added::Broken, Added::Queued] {
            let (sender, mut receiver) = oneshot::channel();
            let mut reply = Reply(Some(sender));
            let changed = reply.added(&song, result);
            assert_eq!(changed, result == Added::Queued);
            if changed {
                assert!(reply.0.is_some());
            } else {
                let Content::Bytes(status, message, _) = receiver.try_recv().unwrap() else {
                    panic!("expected text");
                };
                assert_eq!(status, 404);
                assert_eq!(message, song.unavailable(result == Added::Broken));
            }
        }
    }
}
