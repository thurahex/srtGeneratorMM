# Myanmar SRT

Generate Burmese subtitles from MP3 and MP4 on Windows. Myanmar SRT is a native Rust app that runs the freococo Myanmar ASR model locally on the CPU. Drag in a file and export a timestamped, UTF-8 `.srt`.

- **Offline by default.** No internet connection or API key is needed after the runtime is installed.
- **Built for long recordings.** Audio is decoded in short windows and transcribed in the background. The app shows progress and lets you cancel.
- **Burmese-ready output.** The app joins the model’s syllables into continuous Burmese text within each cue.
- **Optional proofreading.** Gemini can correct a new export or an existing SRT while keeping cue numbers and timestamps.

## Quick start

### Install from GitHub Releases

On 64-bit Windows 10 or 11, download **Myanmar-SRT-Windows-x64.zip** from [GitHub Releases](https://github.com/thurahex/srtGeneratorMM/releases). Extract the entire ZIP and double-click **Install Myanmar SRT.cmd**. The first run downloads the runtime and opens the app. After setup, open `dist\myanmar-srt.exe` and keep the `runtime` folder beside it. Rust and Visual Studio are only needed to build from source.

If you already have the standalone executable, place it in `dist` and run the runtime setup from the source folder.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\Setup.ps1 -RuntimeOnly
```

### Build from source

1. Install [Rust with the MSVC toolchain](https://rustup.rs/) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with **Desktop development with C++**.
2. Open PowerShell in the project folder and run the command below.
3. Open `dist\myanmar-srt.exe`.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\Setup.ps1
```

Setup builds a release executable and installs the ONNX model, ONNX Runtime, and FFmpeg. It verifies the model and vocabulary SHA-256 hashes. Setup needs internet access. Use `-BuildOnly` to rebuild without downloading runtime files. If Windows reports a missing VC runtime, install the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist).

## Generate subtitles with no internet connection

1. Drop in an MP3 or MP4, or choose **File → Open media…**.
2. Leave **Gemini Fix** set to **Off** on the main screen.
3. Choose **Generate SRT** and select a destination. The default uses the media filename with an `.srt` extension.
4. Select **Open output folder** after export.

The app decodes the first audio track, resamples it to 16 kHz mono, and runs the Myanmar model with ONNX Runtime. Short audio windows keep working memory bounded. A background worker keeps the window responsive and reuses the loaded model between files. Subtitle timing is estimated from the model’s CTC output.

## Optional Gemini proofreading

1. Open **Settings → API Settings**. Enter a [Gemini API key](https://aistudio.google.com/apikey), choose a model, and run **Test Burmese correction**.
2. To reuse the key later, click **Save key locally**. Windows encrypts it for the current user. Click **Forget key** to remove it.
3. Set **Gemini Fix** to **On** on the main screen, or choose **File → Correct existing SRT…** to proofread an existing UTF-8 file.
4. Use **Light** or **Dark** in the top bar to switch themes. **Settings → Customize** also lets you adjust the interface scale and add preferred spellings.

Gemini receives subtitle text and any correction instructions. If a batch fails or a cue is missing, the app reports the failure before saving the final file. Gemini requires internet access and a project with access to the selected model. If a request fails, use **Copy error details**. See [Security and privacy](SECURITY.md) and [Google’s Gemini API availability](https://aistudio.google.com/docs/available-regions).

## Development and GitHub

```powershell
cargo fmt --all -- --check
cargo test --locked
cargo build --locked --release --target x86_64-pc-windows-msvc
```

Windows CI runs formatting, tests, and a release build on pushes and pull requests. The media integration test uses local model and media fixtures. Set `MYANMAR_SRT_TEST_RUNTIME` to the runtime directory and set `MYANMAR_SRT_TEST_MEDIA` to the shared filename stem of a Burmese MP3 and MP4 pair, then run:

```powershell
cargo test --locked generates_srt_from_media -- --ignored
```

To test encrypted key storage against your Windows user profile, run `cargo test --locked stores_only_ciphertext_and_can_forget_key -- --ignored`. It uses a temporary file and a synthetic credential.

To publish a source checkout, create an empty GitHub repository, review the files listed by `git status --short`, and replace `OWNER` in the commands below. Runtime files, executable outputs, credentials, and personal MP3, MP4, and SRT files are excluded by `.gitignore`.

```powershell
git add .gitignore .github Cargo.toml Cargo.lock LICENSE README.md SECURITY.md Setup.ps1 Package-Release.ps1 src
git commit -m "Initial release of Myanmar SRT"
git remote add origin https://github.com/OWNER/srtGeneratorMM.git
git push -u origin main
```

To prepare a downloadable GitHub release, run `Package-Release.ps1` after building the executable. Attach `.local\release\Myanmar-SRT-Windows-x64.zip` to a release as a binary asset. The archive contains the app and setup scripts. Runtime downloads happen during installation.

## License and credits

Myanmar SRT’s source is available under the [MIT License](LICENSE). The setup script downloads third-party components separately. For a source-only GitHub release, publish this repository and let users fetch the runtime with the script.

Created by [thurahex on GitHub](https://github.com/thurahex).

- **Myanmar ASR** by freococo and the **ONNX export** by Thura Kyaw are Apache 2.0. [Original model](https://huggingface.co/freococo/myanmar_asr) · [ONNX export](https://huggingface.co/thura2/freococo-myanmar-asr-onnx)
- **ONNX Runtime** is MIT-licensed. [Upstream project](https://github.com/microsoft/onnxruntime)
- **FFmpeg** runs as a separate executable. Setup obtains the Windows Essentials build from Gyan. If distributing an FFmpeg binary, follow that build’s license and corresponding source requirements. [Gyan builds](https://www.gyan.dev/ffmpeg/builds/) · [FFmpeg licensing](https://ffmpeg.org/legal.html)
