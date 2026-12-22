use crate::error::AppError;
use crate::model::VoicePreference;
use crate::quiz::{contains_japanese, strip_furigana_brackets};
use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// External system connector for non-blocking English/Japanese text-to-speech pronunciation.
pub struct TtsSpeaker {
    enabled: bool,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    last_voice_key: Option<String>,
}

impl TtsSpeaker {
    /// Creates a lazy TTS connector that starts the speech worker on first pronunciation request.
    pub fn new_lazy() -> Self {
        Self {
            enabled: true,
            child: None,
            stdin: None,
            last_voice_key: None,
        }
    }

    /// Creates a no-op TTS connector for headless unit/integration tests.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            child: None,
            stdin: None,
            last_voice_key: None,
        }
    }

    /// Speaks an English or Japanese word/sentence asynchronously, interrupting any previous utterance.
    pub fn speak(&mut self, raw_text: &str, voice: VoicePreference) -> Result<(), AppError> {
        if !self.enabled {
            return Ok(());
        }
        let cleaned = sanitize_for_speech(raw_text);
        if cleaned.is_empty() {
            return Ok(());
        }

        self.ensure_worker()?;
        let voice_key = if contains_japanese(&cleaned) {
            "ja".to_string()
        } else {
            voice.sapi_gender().to_string()
        };

        if self.last_voice_key.as_deref() != Some(voice_key.as_str()) {
            let cmd = format!("VOICE {voice_key}\n");
            self.write_command(&cmd)?;
            self.last_voice_key = Some(voice_key);
        }

        let cmd = format!("SPEAK {cleaned}\n");
        self.write_command(&cmd)
    }

    /// Stops any currently playing speech immediately.
    pub fn stop(&mut self) -> Result<(), AppError> {
        if !self.enabled || self.stdin.is_none() {
            return Ok(());
        }
        self.write_command("STOP\n")
    }

    fn ensure_worker(&mut self) -> Result<(), AppError> {
        let needs_spawn = match self.child.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(Some(_)) | Err(_)),
            None => true,
        };

        if !needs_spawn {
            return Ok(());
        }

        self.shutdown_worker();
        let (child, stdin) = spawn_tts_worker()?;
        self.child = Some(child);
        self.stdin = Some(stdin);
        self.last_voice_key = None;
        Ok(())
    }

    fn write_command(&mut self, line: &str) -> Result<(), AppError> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(AppError::Audio(
                "Speech worker stdin is unavailable".to_string(),
            ));
        };

        if let Err(first_err) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            // Worker may have closed; attempt one clean restart and retry.
            self.shutdown_worker();
            let (child, mut fresh_stdin) = spawn_tts_worker()?;
            fresh_stdin
                .write_all(line.as_bytes())
                .and_then(|_| fresh_stdin.flush())
                .map_err(|retry_err| {
                    AppError::Audio(format!(
                        "Failed to send command to TTS worker ({first_err}; retry failed: {retry_err})"
                    ))
                })?;
            self.child = Some(child);
            self.stdin = Some(fresh_stdin);
            self.last_voice_key = None;
        }
        Ok(())
    }

    fn shutdown_worker(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"EXIT\n");
            let _ = stdin.flush();
        }
        if let Some(mut child) = self.child.take() {
            match child.try_wait() {
                Ok(Some(_)) => {}
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }
    }
}

impl Drop for TtsSpeaker {
    fn drop(&mut self) {
        self.shutdown_worker();
    }
}

/// Normalizes vocabulary text (slash variants, inline `[furigana]` brackets) for clean TTS.
pub fn sanitize_for_speech(text: &str) -> String {
    let without_brackets = strip_furigana_brackets(text);
    let replaced = without_brackets.replace(" / ", ", ").replace('/', ", ");
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(target_os = "windows")]
fn spawn_tts_worker() -> Result<(Child, ChildStdin), AppError> {
    let ps_script = r#"
$ProgressPreference = 'SilentlyContinue'
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Rate = 0
$allVoices = $synth.GetInstalledVoices() | Where-Object { $_.Enabled }
$enVoices = $allVoices | Where-Object { $_.VoiceInfo.Culture.Name -like 'en*' }
$jaVoices = $allVoices | Where-Object { $_.VoiceInfo.Culture.Name -like 'ja*' }
$defaultFemale = $enVoices | Where-Object { $_.VoiceInfo.Gender -eq 'Female' } | Select-Object -First 1
if ($defaultFemale) { $synth.SelectVoice($defaultFemale.VoiceInfo.Name) }
$player = $null
$stream = $null
function Stop-Playback {
    if ($script:player) {
        try { $script:player.Stop() } catch {}
        try { $script:player.Dispose() } catch {}
        $script:player = $null
    }
    if ($script:stream) {
        try { $script:stream.Dispose() } catch {}
        $script:stream = $null
    }
}
while ($null -ne ($line = [Console]::In.ReadLine())) {
    try {
        if ($line -eq 'EXIT') { break }
        elseif ($line -eq 'STOP') { Stop-Playback }
        elseif ($line.StartsWith('VOICE ')) {
            $pref = $line.Substring(6).Trim().ToLower()
            if ($pref -eq 'ja') {
                $match = $jaVoices | Select-Object -First 1
            } else {
                $match = $enVoices | Where-Object { $_.VoiceInfo.Gender.ToString().ToLower() -eq $pref } | Select-Object -First 1
            }
            if ($match) { $synth.SelectVoice($match.VoiceInfo.Name) }
        }
        elseif ($line.StartsWith('SPEAK ')) {
            $text = $line.Substring(6).Trim()
            if ($text.Length -gt 0) {
                Stop-Playback
                $ms = New-Object System.IO.MemoryStream
                $synth.SetOutputToWaveStream($ms)
                $synth.Speak($text)
                $synth.SetOutputToNull()
                $ms.Position = 0
                $script:stream = $ms
                $script:player = New-Object System.Media.SoundPlayer($ms)
                $script:player.Play()
            }
        }
    } catch {
        [Console]::Error.WriteLine($_.Exception.ToString())
        exit 1
    }
}
Stop-Playback
$synth.Dispose()
"#;

    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|err| {
        AppError::Audio(format!(
            "Could not start Windows SAPI speech worker via PowerShell: {err}"
        ))
    })?;

    let stdin = child.stdin.take().ok_or_else(|| {
        AppError::Audio("Failed to capture stdin for Windows speech worker".to_string())
    })?;

    Ok((child, stdin))
}

#[cfg(not(target_os = "windows"))]
fn spawn_tts_worker() -> Result<(Child, ChildStdin), AppError> {
    let sh_script = r#"
while IFS= read -r line; do
    case "$line" in
        EXIT) break ;;
        STOP) pkill -f "espeak-ng|say" 2>/dev/null || true ;;
        SPEAK\ *)
            text="${line#SPEAK }"
            if command -v say >/dev/null 2>&1; then
                say "$text" &
            elif command -v espeak-ng >/dev/null 2>&1; then
                espeak-ng "$text" &
            fi
            ;;
    esac
done
"#;

    let mut child = Command::new("sh")
        .args(["-c", sh_script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| AppError::Audio(format!("Could not start speech worker: {err}")))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| AppError::Audio("Failed to capture stdin for speech worker".to_string()))?;

    Ok((child, stdin))
}
