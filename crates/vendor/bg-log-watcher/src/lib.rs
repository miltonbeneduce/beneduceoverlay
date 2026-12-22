use memchr::{memchr_iter, memmem};
use notify::{RecursiveMode, Watcher};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        mpsc::{RecvTimeoutError, sync_channel},
    },
    time::{Duration, Instant, SystemTime},
};

mod config;
pub use config::{LoggingUpdate, configure_logging, default_log_config, discover_logs};

const MAX_LINE: usize = 1024 * 1024;

pub fn latest_power_log(directory: &Path) -> io::Result<Option<PathBuf>> {
    let sessions = fs::read_dir(directory)?;
    let direct = candidate(directory);
    let mut newest_session: Option<(String, PathBuf, SystemTime)> = None;
    for entry in sessions {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("Hearthstone_") {
                let mtime = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                let replace = newest_session
                    .as_ref()
                    .is_none_or(|(best_name, _, _)| name > *best_name);
                if replace {
                    newest_session = Some((name, entry.path(), mtime));
                }
            }
        }
    }
    if let Some((_, session_dir, session_mtime)) = newest_session {
        // Never fall back to a superseded older session's Power.log once Hearthstone has
        // created a newer `Hearthstone_*` session directory (which only creates `Power.log`
        // once the first match of the new session begins).
        let session_log = candidate(&session_dir);
        let best = match (direct, session_log) {
            (Some((d_time, d_path)), Some((s_time, s_path))) => {
                if d_time > s_time {
                    Some(d_path)
                } else {
                    Some(s_path)
                }
            }
            (Some((d_time, d_path)), None) if d_time > session_mtime => Some(d_path),
            (_, Some((_, s_path))) => Some(s_path),
            _ => None,
        };
        return Ok(best);
    }
    Ok(direct.map(|(_, path)| path))
}

fn candidate(directory: &Path) -> Option<(SystemTime, PathBuf)> {
    let path = directory.join("Power.log");
    let metadata = path.metadata().ok()?;
    metadata
        .is_file()
        .then(|| (metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH), path))
}

#[derive(Debug)]
pub enum Update<'a> {
    Opened(&'a Path),
    Line { bytes: &'a [u8], historical: bool },
    CaughtUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchSpan {
    pub match_number: u32,
    pub start_offset: u64,
    pub end_offset: Option<u64>,
    pub completed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachPlan {
    pub attach_offset: u64,
    pub preceding_matches: u32,
    pub skipped_completed: Vec<MatchSpan>,
    pub has_active_match: bool,
}

#[derive(Debug)]
pub enum LatestUpdate<'a> {
    Opened {
        path: &'a Path,
        plan: AttachPlan,
    },
    Line {
        bytes: &'a [u8],
        historical: bool,
    },
    CaughtUp,
    /// Emitted when a newer `Hearthstone_*` session directory supersedes the previously
    /// attached `Power.log` before the new session has created its own `Power.log`.
    Reset,
}

const POWER_PREFIX: &[u8] = b"GameState.DebugPrintPower() - ";
const GAME_PREFIX: &[u8] = b"GameState.DebugPrintGame() - ";
const MAX_RECONNECT_HEADER_BYTES: usize = 4 * 1024 * 1024;

struct BoundaryFinders {
    create_game: memmem::Finder<'static>,
    game_type: memmem::Finder<'static>,
    game_complete: memmem::Finder<'static>,
    power_prefix: memmem::Finder<'static>,
    game_prefix: memmem::Finder<'static>,
}

fn boundary_finders() -> &'static BoundaryFinders {
    static FINDERS: OnceLock<BoundaryFinders> = OnceLock::new();
    FINDERS.get_or_init(|| BoundaryFinders {
        create_game: memmem::Finder::new(b"CREATE_GAME"),
        game_type: memmem::Finder::new(b"GameType="),
        game_complete: memmem::Finder::new(b"tag=STATE value=COMPLETE"),
        power_prefix: memmem::Finder::new(POWER_PREFIX),
        game_prefix: memmem::Finder::new(GAME_PREFIX),
    })
}

fn trim_ascii_bytes(mut bytes: &[u8]) -> &[u8] {
    while let Some((&b, rest)) = bytes.split_first() {
        if b.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    while let Some((&b, rest)) = bytes.split_last() {
        if b.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

fn parse_positive_u32_prefix(bytes: &[u8]) -> bool {
    let trimmed = trim_ascii_bytes(bytes);
    let mut val = 0u32;
    let mut any = false;
    for &b in trimmed {
        if !b.is_ascii_digit() {
            break;
        }
        any = true;
        val = val.saturating_mul(10).saturating_add(u32::from(b - b'0'));
    }
    any && val > 0
}

fn header_has_positive_game_entity_turn(
    file: &mut File,
    finders: &BoundaryFinders,
    start_offset: u64,
    end_offset: u64,
) -> io::Result<bool> {
    let len = end_offset
        .saturating_sub(start_offset)
        .min(MAX_RECONNECT_HEADER_BYTES as u64) as usize;
    if len == 0 {
        return Ok(false);
    }
    let saved_pos = file.stream_position()?;
    file.seek(SeekFrom::Start(start_offset))?;
    let mut buf = vec![0u8; len];
    let mut filled = 0usize;
    while filled < len {
        let n = file.read(&mut buf[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    file.seek(SeekFrom::Start(saved_pos))?;

    let mut in_game_entity = false;
    let mut pos = 0usize;
    let data = &buf[..filled];
    for nl in memchr_iter(b'\n', data) {
        let line = trim_ascii_bytes(&data[pos..nl]);
        pos = nl + 1;
        let Some(p) = finders.power_prefix.find(line) else {
            continue;
        };
        let payload = trim_ascii_bytes(&line[p + POWER_PREFIX.len()..]);
        if payload.starts_with(b"GameEntity EntityID=") {
            in_game_entity = true;
        } else if payload.starts_with(b"Player EntityID=") || payload.starts_with(b"FULL_ENTITY") {
            in_game_entity = false;
        } else if in_game_entity && let Some(val) = payload.strip_prefix(b"tag=TURN value=") {
            if parse_positive_u32_prefix(val) {
                return Ok(true);
            }
        } else if let Some(val) =
            payload.strip_prefix(b"TAG_CHANGE Entity=GameEntity tag=TURN value=")
            && parse_positive_u32_prefix(val)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoundaryKind {
    CreateGame,
    GameType,
    Complete,
}

/// Scans `[0..limit)` in `file` for Battlegrounds match boundaries (`CREATE_GAME` /
/// `GameType=GT_BATTLEGROUNDS` / `STATE=COMPLETE`), preserving `bg-state-engine` reconnect
/// `match_number` semantics without parsing full entity streams.
pub fn scan_power_log_matches(file: &mut File, limit: u64) -> io::Result<Vec<MatchSpan>> {
    file.seek(SeekFrom::Start(0))?;
    let finders = boundary_finders();
    const CHUNK_SIZE: usize = 256 * 1024;
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut carry = 0usize;
    let mut pos = 0u64;
    let mut chunk_file_start = 0u64;
    let mut hits: Vec<(usize, BoundaryKind)> = Vec::new();

    let mut pending_create_offset: Option<u64> = None;
    let mut awaiting_type = false;
    let mut match_open = false;
    let mut bg_match_count = 0u32;
    let mut spans: Vec<MatchSpan> = Vec::new();

    while pos < limit {
        if carry == buf.len() {
            if buf.len() >= MAX_LINE {
                // Single oversized line without newline; discard cleanly.
                carry = 0;
                chunk_file_start = pos;
            } else {
                buf.resize((buf.len() * 2).min(MAX_LINE), 0);
            }
        }
        let max_read = ((limit - pos) as usize).min(buf.len() - carry);
        let n = file.read(&mut buf[carry..carry + max_read])?;
        if n == 0 {
            break;
        }
        pos += n as u64;
        let total = carry + n;
        let scan_len = if pos >= limit {
            total
        } else if let Some(last_nl) = memchr::memrchr(b'\n', &buf[..total]) {
            last_nl + 1
        } else {
            carry = total;
            continue;
        };

        let slice = &buf[..scan_len];
        hits.clear();
        for rel in finders.create_game.find_iter(slice) {
            hits.push((rel, BoundaryKind::CreateGame));
        }
        for rel in finders.game_type.find_iter(slice) {
            hits.push((rel, BoundaryKind::GameType));
        }
        for rel in finders.game_complete.find_iter(slice) {
            hits.push((rel, BoundaryKind::Complete));
        }
        if hits.len() > 1 {
            hits.sort_unstable_by_key(|&(off, _)| off);
        }

        let mut prev_line_lo: Option<usize> = None;
        for &(hit_off, kind) in &hits {
            let line_lo = memchr::memrchr(b'\n', &slice[..hit_off]).map_or(0, |i| i + 1);
            if prev_line_lo == Some(line_lo) {
                continue;
            }
            prev_line_lo = Some(line_lo);
            let line_hi =
                memchr::memchr(b'\n', &slice[hit_off..]).map_or(slice.len(), |i| hit_off + i + 1);
            let line = trim_ascii_bytes(&slice[line_lo..line_hi]);
            let line_start = chunk_file_start + line_lo as u64;
            let line_end = chunk_file_start + line_hi as u64;
            match kind {
                BoundaryKind::CreateGame => {
                    if let Some(p) = finders.power_prefix.find(line)
                        && trim_ascii_bytes(&line[p + POWER_PREFIX.len()..]) == b"CREATE_GAME"
                    {
                        pending_create_offset = Some(line_start);
                        awaiting_type = true;
                    }
                }
                BoundaryKind::GameType => {
                    if let Some(p) = finders.game_prefix.find(line)
                        && let Some(mode) = trim_ascii_bytes(&line[p + GAME_PREFIX.len()..])
                            .strip_prefix(b"GameType=")
                    {
                        if mode.starts_with(b"GT_BATTLEGROUNDS") {
                            if awaiting_type {
                                awaiting_type = false;
                                let resume = match_open
                                    && pending_create_offset.is_some_and(|start| {
                                        header_has_positive_game_entity_turn(
                                            file, finders, start, line_start,
                                        )
                                        .unwrap_or(false)
                                    });
                                match_open = true;
                                if !resume {
                                    bg_match_count += 1;
                                    let start_offset = pending_create_offset.unwrap_or(line_start);
                                    spans.push(MatchSpan {
                                        match_number: bg_match_count,
                                        start_offset,
                                        end_offset: None,
                                        completed: false,
                                    });
                                }
                            }
                        } else {
                            match_open = false;
                            awaiting_type = false;
                        }
                    }
                }
                BoundaryKind::Complete => {
                    if let Some(p) = finders.power_prefix.find(line)
                        && trim_ascii_bytes(&line[p + POWER_PREFIX.len()..])
                            == b"TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE"
                    {
                        match_open = false;
                        if let Some(last) = spans.last_mut()
                            && !last.completed
                        {
                            last.completed = true;
                            last.end_offset = Some(line_end);
                        }
                    }
                }
            }
        }

        let rem = total - scan_len;
        if rem > 0 {
            buf.copy_within(scan_len..total, 0);
        }
        carry = rem;
        chunk_file_start += scan_len as u64;
    }

    Ok(spans)
}

/// Computes the byte offset where live tailing should attach so the current (or latest) match
/// hydrates immediately while completed earlier matches can be backfilled lazily if unsaved.
pub fn plan_latest_attach(file: &mut File, file_len: u64) -> io::Result<AttachPlan> {
    let mut spans = scan_power_log_matches(file, file_len)?;
    let Some(last) = spans.last() else {
        return Ok(AttachPlan {
            attach_offset: 0,
            preceding_matches: 0,
            skipped_completed: Vec::new(),
            has_active_match: false,
        });
    };
    if last.completed {
        let preceding_matches = last.match_number;
        return Ok(AttachPlan {
            attach_offset: file_len,
            preceding_matches,
            skipped_completed: spans,
            has_active_match: false,
        });
    }
    let active = spans.pop().unwrap();
    Ok(AttachPlan {
        attach_offset: active.start_offset,
        preceding_matches: active.match_number.saturating_sub(1),
        skipped_completed: spans,
        has_active_match: true,
    })
}

/// Reads complete lines within `[start_offset..end_offset)` from `path` in sequential chunks.
pub fn read_byte_range_lines(
    path: &Path,
    start_offset: u64,
    end_offset: u64,
    mut consume: impl FnMut(&[u8]),
) -> io::Result<()> {
    if end_offset <= start_offset {
        return Ok(());
    }
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start_offset))?;
    let mut tail = Tail {
        file,
        offset: start_offset,
        history_end: end_offset,
        pending: Vec::new(),
        discard_line: false,
        buf: vec![0; 256 * 1024],
    };
    tail.drain_until(end_offset, |line, _| consume(line))
}

/// Watches before the initial read, so a write during catch-up triggers another drain.
/// The bounded channel coalesces filesystem wake-ups. The file holds the actual data.
pub fn follow(directory: &Path, consume: impl FnMut(Update<'_>)) -> notify::Result<()> {
    follow_until(directory, || false, consume)
}

/// Same as [`follow`], but exits cleanly once `should_stop` returns `true` so callers
/// switching log directories never leak stale background watcher threads.
pub fn follow_until(
    directory: &Path,
    should_stop: impl Fn() -> bool,
    consume: impl FnMut(Update<'_>),
) -> notify::Result<()> {
    follow_until_with_poll(
        directory,
        should_stop,
        || Duration::from_millis(200),
        consume,
    )
}

/// Follows Hearthstone's `Power.log` in `directory` using an adaptive fallback poll interval.
///
/// Rescans the directory for rotated session folders only on filesystem events or every 500 ms so
/// fast live polls (e.g. 25 ms) perform only a cheap read on the already-open file handle.
pub fn follow_until_with_poll(
    directory: &Path,
    should_stop: impl Fn() -> bool,
    mut poll_interval: impl FnMut() -> Duration,
    mut consume: impl FnMut(Update<'_>),
) -> notify::Result<()> {
    if should_stop() {
        return Ok(());
    }
    let (wake, notifications) = sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        match event {
            Ok(event) if event.kind.is_access() => return,
            Ok(event)
                if !event.need_rescan()
                    && !event.paths.is_empty()
                    && !event.paths.iter().any(|path| {
                        path.file_name().is_some_and(|name| {
                            name == "Power.log"
                                || name.to_string_lossy().starts_with("Hearthstone_")
                        })
                    }) =>
            {
                return;
            }
            Err(error) => eprintln!("File watch warning: {error}"),
            _ => {}
        }
        let _ = wake.try_send(());
    })?;
    watcher.watch(directory, RecursiveMode::Recursive)?;
    let mut active: Option<(PathBuf, Option<SystemTime>, Tail)> = None;
    let mut rescan_needed = true;
    let mut last_rescan = Instant::now();

    loop {
        if should_stop() {
            return Ok(());
        }
        if rescan_needed || active.is_none() || last_rescan.elapsed() >= Duration::from_millis(500)
        {
            if let Some(path) = latest_power_log(directory)? {
                let opened = match File::open(&path) {
                    Ok(opened) => Some(opened),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                    Err(error) => return Err(error.into()),
                };
                if let Some(opened) = opened {
                    let metadata = opened.metadata()?;
                    let created = metadata.created().ok();
                    let replace = active.as_ref().is_none_or(|(current, birth, tail)| {
                        current != &path || *birth != created || metadata.len() < tail.offset
                    });
                    if replace {
                        if let Some((_, _, tail)) = &mut active {
                            tail.drain(|bytes, historical| {
                                if !should_stop() {
                                    consume(Update::Line { bytes, historical });
                                }
                            })?;
                        }
                        if should_stop() {
                            return Ok(());
                        }
                        consume(Update::Opened(&path));
                        // Attachments always replay the complete active file first. This lets the
                        // tracker reconstruct a match when it starts after Hearthstone has begun it.
                        active = Some((path, created, Tail::from_start(opened, metadata.len())));
                    }
                }
            }
            last_rescan = Instant::now();
            rescan_needed = false;
        }
        if let Some((_, _, tail)) = &mut active {
            if should_stop() {
                return Ok(());
            }
            let mut received = false;
            tail.drain(|bytes, historical| {
                received = true;
                consume(Update::Line { bytes, historical });
            })?;
            if received {
                consume(Update::CaughtUp);
            }
        }
        if should_stop() {
            return Ok(());
        }
        // Windows often does not report appends to a file that Hearthstone keeps open,
        // so poll as a fallback instead of waiting for a notification forever.
        let timeout = poll_interval().clamp(Duration::from_millis(10), Duration::from_secs(2));
        match notifications.recv_timeout(timeout) {
            Ok(()) => rescan_needed = true,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

/// Same as [`follow_until_with_poll`], except on attaching to an existing `Power.log` it seeks
/// directly to the latest live match's `CREATE_GAME` boundary via [`plan_latest_attach`].
pub fn follow_latest_with_poll(
    directory: &Path,
    should_stop: impl Fn() -> bool,
    mut poll_interval: impl FnMut() -> Duration,
    mut consume: impl FnMut(LatestUpdate<'_>),
) -> notify::Result<()> {
    if should_stop() {
        return Ok(());
    }
    let (wake, notifications) = sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        match event {
            Ok(event) if event.kind.is_access() => return,
            Ok(event)
                if !event.need_rescan()
                    && !event.paths.is_empty()
                    && !event.paths.iter().any(|path| {
                        path.file_name().is_some_and(|name| {
                            name == "Power.log"
                                || name.to_string_lossy().starts_with("Hearthstone_")
                        })
                    }) =>
            {
                return;
            }
            Err(error) => eprintln!("File watch warning: {error}"),
            _ => {}
        }
        let _ = wake.try_send(());
    })?;
    watcher.watch(directory, RecursiveMode::Recursive)?;
    let mut active: Option<(PathBuf, Option<SystemTime>, Tail)> = None;
    let mut rescan_needed = true;
    let mut last_rescan = Instant::now();

    loop {
        if should_stop() {
            return Ok(());
        }
        if rescan_needed || active.is_none() || last_rescan.elapsed() >= Duration::from_millis(500)
        {
            if let Some(path) = latest_power_log(directory)? {
                let opened = match File::open(&path) {
                    Ok(opened) => Some(opened),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                    Err(error) => return Err(error.into()),
                };
                if let Some(mut opened) = opened {
                    let metadata = opened.metadata()?;
                    let created = metadata.created().ok();
                    let replace = active.as_ref().is_none_or(|(current, birth, tail)| {
                        current != &path || *birth != created || metadata.len() < tail.offset
                    });
                    if replace {
                        if let Some((_, _, tail)) = &mut active {
                            tail.drain(|bytes, historical| {
                                if !should_stop() {
                                    consume(LatestUpdate::Line { bytes, historical });
                                }
                            })?;
                        }
                        if should_stop() {
                            return Ok(());
                        }
                        let plan = plan_latest_attach(&mut opened, metadata.len())?;
                        let attach_offset = plan.attach_offset;
                        consume(LatestUpdate::Opened { path: &path, plan });
                        active = Some((
                            path,
                            created,
                            Tail::from_offset(opened, attach_offset, metadata.len()),
                        ));
                    }
                }
            } else if active.take().is_some() {
                consume(LatestUpdate::Reset);
            }
            last_rescan = Instant::now();
            rescan_needed = false;
        }
        if let Some((_, _, tail)) = &mut active {
            if should_stop() {
                return Ok(());
            }
            let mut received = false;
            tail.drain(|bytes, historical| {
                received = true;
                consume(LatestUpdate::Line { bytes, historical });
            })?;
            if received {
                consume(LatestUpdate::CaughtUp);
            }
        }
        if should_stop() {
            return Ok(());
        }
        let timeout = poll_interval().clamp(Duration::from_millis(10), Duration::from_secs(2));
        match notifications.recv_timeout(timeout) {
            Ok(()) => rescan_needed = true,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

struct Tail {
    file: File,
    offset: u64,
    history_end: u64,
    pending: Vec<u8>,
    discard_line: bool,
    buf: Vec<u8>,
}

impl Tail {
    fn from_start(file: File, history_end: u64) -> Self {
        Self::from_offset(file, 0, history_end)
    }

    fn from_offset(mut file: File, start_offset: u64, history_end: u64) -> Self {
        let _ = file.seek(SeekFrom::Start(start_offset));
        Self {
            file,
            offset: start_offset,
            history_end,
            pending: Vec::new(),
            discard_line: false,
            buf: vec![0; 256 * 1024],
        }
    }

    fn drain(&mut self, consume: impl FnMut(&[u8], bool)) -> io::Result<()> {
        self.drain_until(u64::MAX, consume)
    }

    fn drain_until(&mut self, limit: u64, mut consume: impl FnMut(&[u8], bool)) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(self.offset))?;
        while self.offset < limit {
            let max_read = ((limit - self.offset).min(self.buf.len() as u64)) as usize;
            let length = self.file.read(&mut self.buf[..max_read])?;
            if length == 0 {
                return Ok(());
            }
            let batch_offset = self.offset;
            self.offset += length as u64;
            let chunk = &self.buf[..length];
            let mut start = 0;
            for end in memchr_iter(b'\n', chunk) {
                let part = &chunk[start..end];
                let historical = batch_offset + (end as u64) < self.history_end;
                if !self.discard_line {
                    if self.pending.is_empty() {
                        consume(part.strip_suffix(b"\r").unwrap_or(part), historical);
                    } else if self.pending.len() + part.len() <= MAX_LINE {
                        self.pending.extend_from_slice(part);
                        consume(
                            self.pending.strip_suffix(b"\r").unwrap_or(&self.pending),
                            historical,
                        );
                    }
                }
                self.pending.clear();
                self.discard_line = false;
                start = end + 1;
            }
            if self.pending.len() + length - start > MAX_LINE {
                self.pending.clear();
                self.discard_line = true;
            } else if !self.discard_line {
                self.pending.extend_from_slice(&chunk[start..]);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn keeps_partial_lines_across_drains_and_resumes_at_exact_offset() {
        let mut writer = tempfile::NamedTempFile::new().unwrap();
        let mut lines = Vec::new();
        write!(writer, "one\r\ntw").unwrap();
        let mut tail = Tail::from_start(writer.reopen().unwrap(), 7);
        tail.drain(|line, historical| lines.push((line.to_vec(), historical)))
            .unwrap();
        assert_eq!(lines, [(b"one".to_vec(), true)]);
        writeln!(writer, "o").unwrap();
        tail.drain(|line, historical| lines.push((line.to_vec(), historical)))
            .unwrap();
        tail.drain(|line, historical| lines.push((line.to_vec(), historical)))
            .unwrap();
        assert_eq!(lines, [(b"one".to_vec(), true), (b"two".to_vec(), false)]);
    }

    #[test]
    fn follow_until_stops_promptly_when_signaled() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let dir = tempfile::tempdir().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_watcher = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            follow_until(dir.path(), || stop_watcher.load(Ordering::Acquire), |_| {})
        });
        std::thread::sleep(Duration::from_millis(40));
        stop.store(true, Ordering::Release);
        let res = handle.join().expect("watcher thread joined");
        assert!(res.is_ok(), "follow_until failed: {res:?}");
    }

    #[test]
    fn adaptive_poll_delivers_appended_line_promptly() {
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        };
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("Power.log");
        let mut writer = File::create(&log_path).unwrap();
        writeln!(writer, "initial").unwrap();
        writer.flush().unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let stop_watcher = Arc::clone(&stop);
        let seen = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let seen_watcher = Arc::clone(&seen);

        let handle = std::thread::spawn(move || {
            follow_until_with_poll(
                dir.path(),
                || stop_watcher.load(Ordering::Acquire),
                || Duration::from_millis(20),
                |update| {
                    if let Update::Line { bytes, .. } = update {
                        seen_watcher.lock().unwrap().push(bytes.to_vec());
                    }
                },
            )
        });

        let wait_init = Instant::now();
        while !seen.lock().unwrap().iter().any(|l| l == b"initial") {
            assert!(
                wait_init.elapsed() < Duration::from_secs(2),
                "initial line not seen in time"
            );
            std::thread::sleep(Duration::from_millis(5));
        }

        let start = Instant::now();
        writeln!(writer, "LIVE_LINE").unwrap();
        writer.flush().unwrap();

        while !seen.lock().unwrap().iter().any(|l| l == b"LIVE_LINE") {
            assert!(
                start.elapsed() < Duration::from_millis(150),
                "appended line took {:?} (> 150 ms)",
                start.elapsed()
            );
            std::thread::sleep(Duration::from_millis(5));
        }

        stop.store(true, Ordering::Release);
        let res = handle.join().expect("watcher thread joined");
        assert!(res.is_ok(), "follow_until_with_poll failed: {res:?}");
    }

    #[test]
    fn plan_latest_attach_skips_completed_matches_and_tracks_match_number() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("Power.log");
        let m1 = "\
D 18:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:00:00.0000002 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n\
D 18:05:00.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n";
        let non_bg = "\
D 18:06:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:06:00.0000002 GameState.DebugPrintGame() - GameType=GT_RANKED\n\
D 18:07:00.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n";
        let m2 = "\
D 18:10:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:10:00.0000002 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS_DUO\n\
D 18:20:00.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n";
        let m3_active = "\
D 18:25:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:25:00.0000002 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n\
D 18:25:10.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1\n";
        let full = format!("{m1}{non_bg}{m2}{m3_active}");
        std::fs::write(&log_path, &full).unwrap();

        let mut file = File::open(&log_path).unwrap();
        let len = file.metadata().unwrap().len();
        let plan = plan_latest_attach(&mut file, len).unwrap();

        assert!(plan.has_active_match);
        assert_eq!(plan.preceding_matches, 2);
        assert_eq!(
            plan.attach_offset,
            (m1.len() + non_bg.len() + m2.len()) as u64
        );
        assert_eq!(plan.skipped_completed.len(), 2);
        assert_eq!(plan.skipped_completed[0].match_number, 1);
        assert_eq!(plan.skipped_completed[0].start_offset, 0);
        assert_eq!(plan.skipped_completed[0].end_offset, Some(m1.len() as u64));
        assert_eq!(plan.skipped_completed[1].match_number, 2);
        assert_eq!(
            plan.skipped_completed[1].start_offset,
            (m1.len() + non_bg.len()) as u64
        );
        assert_eq!(
            plan.skipped_completed[1].end_offset,
            Some((m1.len() + non_bg.len() + m2.len()) as u64)
        );
    }

    #[test]
    fn plan_latest_attach_handles_all_completed_and_mid_match_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("Power.log");
        let completed_only = "\
D 18:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:00:00.0000002 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n\
D 18:05:00.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n";
        std::fs::write(&log_path, completed_only).unwrap();
        let mut file = File::open(&log_path).unwrap();
        let len = file.metadata().unwrap().len();
        let plan = plan_latest_attach(&mut file, len).unwrap();
        assert!(!plan.has_active_match);
        assert_eq!(plan.attach_offset, len);
        assert_eq!(plan.preceding_matches, 1);
        assert_eq!(plan.skipped_completed.len(), 1);

        // Append active match #2 plus a mid-match reconnect (`tag=TURN value=5` indented under `GameEntity` before `GameType`).
        let m2_start = "\
D 18:10:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:10:00.0000002 GameState.DebugPrintPower() -     GameEntity EntityID=1\n\
D 18:10:00.0000003 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n\
D 18:11:00.0000001 GameState.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=TURN value=5\n";
        let m2_reconnect = "\
D 18:12:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:12:00.0000002 GameState.DebugPrintPower() -     GameEntity EntityID=1\n\
D 18:12:00.0000003 GameState.DebugPrintPower() -         tag=TURN value=5\n\
D 18:12:00.0000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n";
        std::fs::write(
            &log_path,
            format!("{completed_only}{m2_start}{m2_reconnect}"),
        )
        .unwrap();
        let mut file2 = File::open(&log_path).unwrap();
        let len2 = file2.metadata().unwrap().len();
        let plan2 = plan_latest_attach(&mut file2, len2).unwrap();
        assert!(plan2.has_active_match);
        assert_eq!(plan2.preceding_matches, 1);
        assert_eq!(plan2.attach_offset, completed_only.len() as u64);
        assert_eq!(plan2.skipped_completed.len(), 1);
    }

    #[test]
    fn plan_latest_attach_handles_indented_gamestate_and_ignores_ptl_complete() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("Power.log");
        let m1 = "\
D 18:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:00:00.0000002 GameState.DebugPrintPower() -     GameEntity EntityID=10\n\
D 18:00:00.0000003 GameState.DebugPrintPower() -     Player EntityID=11 PlayerID=1\n\
D 18:00:00.0000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n\
D 18:05:00.0000001 PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n\
D 18:05:01.0000001 GameState.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n";
        let m2 = "\
D 18:10:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n\
D 18:10:00.0000002 GameState.DebugPrintPower() -     GameEntity EntityID=20\n\
D 18:10:00.0000003 GameState.DebugPrintPower() -         tag=TURN value=0\n\
D 18:10:00.0000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS\n";
        std::fs::write(&log_path, format!("{m1}{m2}")).unwrap();
        let mut file = File::open(&log_path).unwrap();
        let len = file.metadata().unwrap().len();
        let plan = plan_latest_attach(&mut file, len).unwrap();
        assert!(plan.has_active_match);
        assert_eq!(plan.preceding_matches, 1);
        assert_eq!(plan.attach_offset, m1.len() as u64);
        assert_eq!(plan.skipped_completed.len(), 1);
        assert_eq!(plan.skipped_completed[0].end_offset, Some(m1.len() as u64));
    }

    #[test]
    fn latest_power_log_ignores_older_session_when_newer_session_has_no_power_log() {
        let dir = tempfile::tempdir().unwrap();
        let old_session = dir.path().join("Hearthstone_2026_12_19_12_19_37");
        let new_session = dir.path().join("Hearthstone_2026_12_19_22_30_31");
        std::fs::create_dir_all(&old_session).unwrap();
        let old_log = old_session.join("Power.log");
        std::fs::write(&old_log, "old combat\n").unwrap();

        assert_eq!(latest_power_log(dir.path()).unwrap(), Some(old_log));

        // Relogin creates a newer Hearthstone_* directory without Power.log yet.
        std::fs::create_dir_all(&new_session).unwrap();
        assert_eq!(latest_power_log(dir.path()).unwrap(), None);

        // Once the first match of the new session creates Power.log, attach immediately.
        let new_log = new_session.join("Power.log");
        std::fs::write(&new_log, "new match\n").unwrap();
        assert_eq!(latest_power_log(dir.path()).unwrap(), Some(new_log));
    }

    #[test]
    fn follow_latest_emits_reset_when_newer_session_dir_supersedes_active_log() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let dir = tempfile::tempdir().unwrap();
        let old_session = dir.path().join("Hearthstone_2026_12_19_12_19_37");
        std::fs::create_dir_all(&old_session).unwrap();
        std::fs::write(
            old_session.join("Power.log"),
            "D 12:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME\n",
        )
        .unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let stop_w = Arc::clone(&stop);
        let opened = Arc::new(AtomicBool::new(false));
        let opened_w = Arc::clone(&opened);
        let reset = Arc::new(AtomicBool::new(false));
        let reset_w = Arc::clone(&reset);

        let dir_path = dir.path().to_path_buf();
        let handle = std::thread::spawn(move || {
            follow_latest_with_poll(
                &dir_path,
                || stop_w.load(Ordering::Acquire),
                || Duration::from_millis(20),
                |upd| match upd {
                    LatestUpdate::Opened { .. } => opened_w.store(true, Ordering::Release),
                    LatestUpdate::Reset => reset_w.store(true, Ordering::Release),
                    _ => {}
                },
            )
        });

        let t0 = Instant::now();
        while !opened.load(Ordering::Acquire) {
            assert!(
                t0.elapsed() < Duration::from_secs(2),
                "never opened old log"
            );
            std::thread::sleep(Duration::from_millis(10));
        }

        // Simulate Hearthstone relogin creating a newer empty session folder.
        std::fs::create_dir_all(dir.path().join("Hearthstone_2026_12_19_22_30_31")).unwrap();

        let t1 = Instant::now();
        while !reset.load(Ordering::Acquire) {
            assert!(t1.elapsed() < Duration::from_secs(2), "never emitted Reset");
            std::thread::sleep(Duration::from_millis(10));
        }

        stop.store(true, Ordering::Release);
        handle.join().unwrap().unwrap();
    }
}
