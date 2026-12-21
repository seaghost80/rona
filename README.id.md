<div align="center">

# Rona

**Penyunting foto dan RAW gratis yang berjalan sepenuhnya di HP Android.**

[English](README.md) · **Bahasa Indonesia**

</div>

---

> **Rona bukan proyek murni Seaghost Creative.** Rona adalah adaptasi Android dari
> **[LightCraft](https://github.com/storytold/lightcraft)**, penyunting foto open-source buatan
> **tim dan komunitas ArtCraft**. Mesin penyunting, antarmuka, dan sebagian besar kode di repo ini
> adalah karya mereka. Seaghost Creative menambahkan lapisan Android (tata letak sentuh, akses berkas,
> pembaruan di dalam app, masker AI di HP) dan menerbitkannya sebagai Rona.
>
> Rona **tidak berafiliasi dengan, tidak disponsori, dan tidak didukung oleh tim ArtCraft**. Laporkan
> masalah Rona di sini, bukan ke proyek LightCraft.

## Fitur

- Cahaya, warna, HSL, kurva, potong, hapus noda, tanda air
- Masker AI di HP: langit, subjek, dan wajah, ditambah masker kuas, gradasi, warna, dan cahaya
- Berkas RAW dari banyak kamera, juga JPEG/PNG
- Salin dan tempel suntingan antarfoto, ekspor ke galeri
- Tanpa akun, tanpa langganan; foto tidak diunggah ke mana pun

Butuh Android 12 ke atas di HP 64-bit (arm64).

## Unduh

APK bertanda tangan ada di [aplikasi.seaghostcreative.com](https://aplikasi.seaghostcreative.com).
Versi baru ditawarkan dari dalam app lewat banner pembaruan.

## Kode

| Jalur | Isi |
|---|---|
| `apps/lightcraft-android/` | **Lapisan Android Rona** (Seaghost Creative): host Rust untuk UI egui, activity Java, akses berkas (SAF), pembaruan, uji mandiri |
| `crates/`, `apps/lightcraft*`, `assets/` | **LightCraft** karya tim ArtCraft, dengan sedikit perubahan untuk HP (masker AI, sentuhan, ekspor) |
| `docs/LIGHTCRAFT-README.md` | README asli LightCraft |

Cara membangun app Android: [`apps/lightcraft-android/README.md`](apps/lightcraft-android/README.md).
Kunci tanda tangan rilis tidak ada di repo ini.

## Lisensi

Sama dengan LightCraft: **MIT ATAU Apache-2.0**, silakan pilih ([`LICENSE-MIT`](LICENSE-MIT),
[`LICENSE-APACHE`](LICENSE-APACHE)). LightCraft © 2026 ArtCraft Team dan para kontributor LightCraft;
perubahan Rona © 2026 Seaghost Creative dengan lisensi yang sama. Materi pihak ketiga yang ikut
(font, model AI, foto contoh) tetap memakai lisensinya sendiri, tercantum di [`NOTICE`](NOTICE) dan
[`assets/ATTRIBUTION.md`](assets/ATTRIBUTION.md).

Nama dan logo ArtCraft adalah merek dagang ArtCraft Team dan tidak termasuk lisensi ini. Sesuai
syarat merek LightCraft untuk versi ubahan, logo ArtCraft sudah dibuang dari repo ini dan tidak
dipakai di Rona.

---

<div align="center">

Adaptasi Android oleh **Seaghost Creative** · Berbasis **LightCraft** karya tim ArtCraft

</div>
