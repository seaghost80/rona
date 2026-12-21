<div align="center">

# Rona

**A free photo and RAW editor that runs entirely on your Android phone.**

**English** · [Bahasa Indonesia](README.id.md)

</div>

---

> **Rona is not an original Seaghost Creative project.** It is an Android adaptation of
> **[LightCraft](https://github.com/storytold/lightcraft)**, the open-source photo editor made by the
> **ArtCraft team and community**. The editing engine, the interface and most of the code in this
> repository are theirs. Seaghost Creative added the Android shell (touch layout, file access,
> in-app updates, AI masks on the phone) and publishes the app as Rona.
>
> Rona is **not affiliated with, sponsored or endorsed by the ArtCraft team**. Please report Rona
> problems here, not to the LightCraft project.

## What it does

- Light, color, HSL, curves, crop, spot removal, watermark
- AI masks on the phone: sky, subject and face, plus brush, gradient, color and luminance masks
- RAW files from many cameras, as well as JPEG/PNG
- Copy and paste edits between photos, export to the gallery
- No account, no subscription; photos are never uploaded anywhere

Requires Android 12 or newer on a 64-bit (arm64) phone.

## Download

The signed APK is on [aplikasi.seaghostcreative.com](https://aplikasi.seaghostcreative.com). The app
offers new versions itself through an update banner.

## Code

| Path | What it is |
|---|---|
| `apps/lightcraft-android/` | **Rona's Android shell** (Seaghost Creative): Rust host for the egui UI, Java activity, file access (SAF), updater, self-test |
| `crates/`, `apps/lightcraft*`, `assets/` | **LightCraft** by the ArtCraft team, with small changes for the phone (AI masks, touch, export) |
| `docs/LIGHTCRAFT-README.md` | The original LightCraft README |

Build instructions for the Android app: [`apps/lightcraft-android/README.md`](apps/lightcraft-android/README.md).
The release signing key is not in this repository.

## License

Same as LightCraft: **MIT OR Apache-2.0**, at your option ([`LICENSE-MIT`](LICENSE-MIT),
[`LICENSE-APACHE`](LICENSE-APACHE)). LightCraft is copyright © 2026 ArtCraft Team and the LightCraft
contributors; Rona's changes are copyright © 2026 Seaghost Creative under the same license. Bundled
third-party material (fonts, AI models, sample photos) keeps its own license, listed in
[`NOTICE`](NOTICE) and [`assets/ATTRIBUTION.md`](assets/ATTRIBUTION.md).

The ArtCraft name and logos are trademarks of the ArtCraft Team and are not part of this license.
As LightCraft's brand terms require for modified versions, the ArtCraft logos have been removed
from this repository and Rona does not use them.

---

<div align="center">

Android adaptation by **Seaghost Creative** · Based on **LightCraft** by the ArtCraft team

</div>
