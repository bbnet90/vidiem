[English](README.md) | **Türkçe**

# ViDiem

Linux için, tamamen kendi bilgisayarında çalışan bir video düzenleyici. Hesap yok, yükleme yok, sunucu yok.
Rust ile yazıldı; bütün çizimi ekran kartı yapar. Henüz çok yeni: çalışmayan bir şey görürsen lütfen [bildir](https://github.com/bbnet90/vidiem/issues).

![Zaman çizelgesinde başlık, altyazı, geçiş ve müzik olan bir film](docs/images/timeline.jpg)

## Neler yapabilir?

- **Zaman çizelgesi:** boşluklarını kendisi kapatan bir ana iz, üstünde görüntü ve yazı izleri, altında ses izleri. Bölme, kırpma, yapışma, gruplama, işaretçiler, geri alma.
- **Görüntü:** taşıma, boyutlandırma, döndürme, kırpma, karıştırma ve anahtar karelerle canlandırma; renkler, eğriler, tek tek renkler, LUT dosyaları (.cube), filtreler, efektler, yeşil perde, geçişler. *Bölge*, görüntünün yalnızca bir kısmını değiştirir ya da maske olarak çalışır.
- **Hareket:** hız eğrileri, geriye oynatma, kare dondurma, titreyen görüntüyü sabitleme, bir yazının ya da bölgenin videodaki bir şeyi takip etmesi. Ana izi kestiğinde yazılar, katmanlar ve sesler ait oldukları anda kalır.
- **İnsanlar:** arka plandan ayırma ya da yatay bir video dikey olurken kişiyi kadrajda tutma. Bu işlem kendi bilgisayarında yapılır.
- **Yumuşak ağır çekim:** ekran kartı, dosyadaki karelerin arasına yeni kareler üretir.
- **Yazı ve altyazı:** başlıklar, SRT dosyaları ve konuşmadan, internetsiz, kendi bilgisayarında oluşturulan altyazılar. Konuşma modeli (0,6 GB, küçüğü 0,2 GB) sen isteyince bir kez indirilir. Bilgisayarında modeliyle birlikte faster-whisper varsa ViDiem onu bulup kullanır. İstersen bu işi kendi anahtarınla [OpenRouter](https://openrouter.ai) da yapabilir; o zaman ses oraya gönderilir. On iki görünümde kelimeler söylendikçe hareket eder.
- **Yapay zekâ, yalnızca istersen:** kendi OpenRouter anahtarınla bir dil modeli altyazıları çevirir ya da düzeltir, en iyi anları işaretler; başlık, açıklama ve etiket yazar. Yalnızca altyazı metni gönderilir.
- **Ses:** belirme ve kaybolma, çapraz geçiş, ton, ses efektleri, gürültü temizleme, konuşma sırasında kısılan müzik, eşit ses düzeyi, ritim, ses kaydı. Hızlandırılan klibin ses perdesi değişmez.
- **Dışa aktarma:** 4K'ya kadar MP4 (H.264 veya HEVC, AAC), yalnızca ses, bir bölüm ya da tek kare. Sürücüsü destekliyorsa NVIDIA, Intel ve AMD kartları kodlar; desteklemiyorsa işlemci yapar. Filigran yok, sınır yok.
- **Güvende olan projeler:** sen çalışırken kaydedilir, on dakikada bir önceki sürüm saklanır; silinen projeler geri getirilebilir.
- Türkçe ve İngilizce.

Videoların hiçbir zaman değiştirilmez ve projenin içine kopyalanmaz.

| | |
|---|---|
| ![Geçişler ve görüntüde hareketli altyazı](docs/images/transitions.jpg) | ![Filtreler](docs/images/filters.jpg) |

Resimlerdeki film, [Big Buck Bunny](https://peach.blender.org) fragmanıdır, © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

## Kurulum

[ViDiem-linux-x86_64.tar.gz](https://github.com/bbnet90/vidiem/releases/latest/download/ViDiem-linux-x86_64.tar.gz) dosyasını indir, sonra:

```sh
tar xf ViDiem-linux-x86_64.tar.gz
sh vidiem/install.sh
```

Parola gerekmez; yalnızca senin kullanıcın için kurulur. Uygulama menüsünden **ViDiem**'i aç ya da `vidiem` yaz. Kendi FFmpeg'i içinde gelir.

| Gerekenler | |
|---|---|
| İşlemci | 64 bit Intel veya AMD, yaklaşık 2013 ya da daha yeni |
| Ekran kartı | Vulkan destekleyen bir kart ya da tümleşik grafik |
| Sistem | Ubuntu 22.04, Debian 12 veya openSUSE Leap 16 kadar yeni |

Ubuntu 22.04 ve 24.04, Debian 12, Fedora 43 ve 45, Arch ve openSUSE Leap 16 üzerinde denendi; gerçek ekran kartıyla yalnızca Fedora'da (NVIDIA ve Intel). AMD kartları henüz denenmedi.

**Kaldırma:** `~/.local/lib/vidiem`, `~/.local/bin/vidiem`, `~/.local/share/applications/io.github.bbnet90.ViDiem.desktop` ve `~/.local/share/icons/hicolor/scalable/apps/io.github.bbnet90.ViDiem.svg` öğelerini sil. Projelerin, kayıtların, konuşma modellerin ve ayarların (verdiysen OpenRouter anahtarınla birlikte) `~/.local/share/vidiem` içindedir; bu klasörü yalnızca onları da kaybetmek istiyorsan sil.

**[Command Center](https://github.com/bbnet90/command-center) ile:** `command-center add vidiem` yaz, sonra ViDiem'i oradan aç. İndirmeden önce sorar.

### Kendin derle

Rust, clang ve FFmpeg 9, ALSA, fontconfig, Wayland ile libxkbcommon'ın geliştirme dosyaları gerekir. Sonra `sh native/install.sh` çalıştır. İnsanları bulma özelliği, `native/ai` içinde `libonnxruntime.so` (ONNX Runtime) ve `modnet.onnx` (MODNet) ister; bunlar olmadan geri kalanı çalışır. Kendi bilgisayarında altyazı için `vidiem-listen` gerekir: `sh native/listen/build.sh` onu [whisper.cpp](https://github.com/ggml-org/whisper.cpp) ile aynı klasöre derler; ardından kurulumu yeniden çalıştır. İndirilen paketin nasıl hazırlandığı: [native/package](native/package/README.md) (İngilizce).

## Gizlilik

ViDiem yalnızca bilgisayarındaki dosyaları açar ve kendiliğinden hiçbir şey göndermez. İnterneti üç iş için, her birini yalnızca sen isteyince kullanır: konuşma modelini indirmek (Hugging Face), OpenRouter ile altyazı ve yapay zekâ bölümü. Anahtarın, yalnızca senin kullanıcının okuyabildiği `~/.local/share/vidiem/settings.json` dosyasında durur.

## Henüz olmayanlar

Klip içinde klip, şarkıdan sesi ayırma, yazıyı seslendirme, ekran kaydı, Android.

## Geliştiriciler için

`native` içinde `cargo test --release` testleri çalıştırır. `core` düzenleme kurallarını tutar; `engine` okur, çizer, sesi karıştırır ve dışa aktarır; `app` penceredir.
TypeScript ile yazılan ilk sürüm `src` ve `linux` içindedir: [docs/architecture.md](docs/architecture.md) (İngilizce).

## Lisans

[MIT](LICENSE). İndirilen paket x264 ve x265 ile derlenmiş FFmpeg de içerdiği için bütün olarak GNU GPL sürüm 2 veya sonrasına tabidir; kaynak kodları sürüm sayfasında yanında, bütün lisans metinleri `licenses` klasöründedir. Pencere egui (MIT/Apache-2.0), [Lucide](https://lucide.dev) simgeleri (ISC) ve Inter yazı tipini (OFL) kullanır. Konuşma whisper.cpp, OpenAI'ın Whisper modelleri ve Silero VAD (hepsi MIT) ile tanınır.
