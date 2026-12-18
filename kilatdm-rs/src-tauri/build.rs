fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            // Daftarkan perintah shell agar tauri-build men-generate permission
            // `allow-open-external`/`deny-open-external` dan
            // `allow-save-file-as`/`deny-save-file-as` untuk aplikasi.
            //
            // Jendela memuat UI dari origin remote (engine http://127.0.0.1:3010),
            // dan untuk origin remote perintah aplikasi TIDAK otomatis
            // diizinkan — capability `main` harus menyebut permission
            // `allow-…` secara eksplisit. Dulu (v2.0.4 ke bawah) capability
            // hanya memuat `core:default`, sehingga invoke `save_file_as`
            // dari UI gagal: "Command save_file_as not allowed by ACL" —
            // dialog simpan native mati di semua installer desktop.
            .app_manifest(tauri_build::AppManifest::new().commands(&[
                "open_external",
                "save_file_as",
            ])),
    )
    .expect("gagal menjalankan tauri-build");
}
