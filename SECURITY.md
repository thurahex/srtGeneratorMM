# Security and privacy

## Local processing

Myanmar SRT transcribes files locally by default. This path uses FFmpeg and ONNX Runtime and needs neither an internet connection nor a Gemini key once the runtime is installed. The app collects no telemetry and makes no cloud requests during offline transcription.

## Gemini keys

**Settings → API Settings → Save key locally** encrypts the key using Windows Data Protection API (DPAPI) for the current Windows user. The encrypted file lives at %LOCALAPPDATA%\Myanmar SRT\gemini-key.dpapi, outside the project and portable app folders. Ordinary preferences live in settings.json and contain no key. The app never writes a plaintext key to a file.

A pasted key stays in the app session until you save it. **Forget key** removes the encrypted file and clears the in-app key. If you separately configured GEMINI_API_KEY in Windows, removing the local file does not remove that environment variable. The variable remains supported for users who already use it.

DPAPI protects the saved key at rest. Software already running as the same Windows account may be able to access the credential. If a key is exposed, revoke or rotate it in [Google AI Studio](https://aistudio.google.com/apikey). [Microsoft DPAPI documentation](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)

## Network requests

Gemini is used only when you turn on automatic correction, choose **Correct existing SRT**, or run the API test. The app sends cue text and any correction instructions to generativelanguage.googleapis.com over HTTPS. The key goes in Google's authentication header and is passed to the Windows HTTPS helper through standard input. It is excluded from command arguments, subtitles, normal preferences, and copied error details. Gemini requests never attach the original audio, video, filenames, or subtitle timestamps. [Gemini API key documentation](https://aistudio.google.com/docs/api-key)

## Reporting a security issue

Use GitHub's private vulnerability reporting if the repository owner has enabled it, or contact the maintainer privately. Include the app version and steps to reproduce using sample data. Keep API keys, personal media, and private subtitle content out of issues and pull requests.
