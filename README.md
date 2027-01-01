# Lodos

Rust ile yazılmış hafif bir Spotify istemcisi. Kişisel kullanım içindir, Spotify'ın ürünü değildir.

## Gizli sayı

Adında "Spider-Verse" geçen çalma listesine girince Lodos kendi çizgi romanına dönüşür: **Poyraz: Fırtına Sayısı**. Şarkılar kâğıt şeritlere basılır, başlık kayar, şarkı değişince ses efekti patlar. Poyraz'a tıklarsan konuşur. Listeden çıkınca uygulama eski hâline döner.

## Kurulum

1. `Lodos.exe` dosyasını aç.
2. https://developer.spotify.com/dashboard/create adresinde bir uygulama oluştur. Web API kutusunu işaretle, Redirect URI olarak `http://127.0.0.1:8888/callback` yaz.
3. Client ID'yi Lodos'a yapıştırıp giriş yap. Client secret gerekmez.
4. Şarkıların bu bilgisayarda çalması için sağ üstteki Ayarlar'dan ses motorunu kur: indir, anahtarı yapıştır, bir kez eşleştir.

Spotify Premium gerekir. Ses motoru (Spotify'ın Soloist programı) 90 günde bir yenilenmek ister, Lodos zamanı gelince söyler. Spotify girişi de 180 günde bir tekrarlanır.

## Kısayollar

- Boşluk: çal / duraklat
- Ctrl + sağ / sol: sonraki / önceki
- Ctrl + F: ara
- F11 veya Ctrl + E: Aura Mode. İçindeyken Esc çıkar, boşluk duraklatır, sağ / sol 5 saniye sarar

## Kapatma

Pencereyi kapatınca Lodos saatin yanında çalmaya devam eder. Tamamen çıkmak için oradaki simgeye sağ tıkla. Ayarlar'dan değiştirebilirsin.

## Listeler ve panel

- Listenin yanındaki iğneye basınca liste üste sabitlenir.
- Alttaki kapağa tıklayınca sağda şarkı paneli açılır: kapak, sözler ve sıradaki şarkılar.
- Şarkıya sağ tıkla ya da üç noktaya bas: sıraya ekle, listeye ekle, listeden çıkar.
- Şarkı kartları Resimler klasöründeki Lodos klasörüne kaydedilir.

## Görev çubuğu

Lodos'un görev çubuğu simgesinin üstünde bekle: önizlemenin altında beğen, önceki, çal / duraklat ve sonraki düğmeleri çıkar.

## Sözler ve Aura Mode

- Sözler gönüllülerin yazdığı [LRCLIB](https://lrclib.net) arşivinden gelir. Bunun için şarkının adı, sanatçısı, albümü ve süresi oraya gönderilir. Her şarkının sözü yoktur.
- Bir satıra tıklayınca şarkı oraya sarar. Sözler kayıyorsa sağ üstteki Geciktir / Öne al düğmelerini kullan.
- Arşivde yalnızca satır zamanları varsa kelimelerin anı tahmin edilir.
- Aura Mode, bilgisayarın çaldığı sesi vuruşu bulmak için ölçer; kaydetmez, göndermez. Şarkı başka bir cihazda çalıyorsa ışıklar kelimelere göre hareket eder.
- On bir sahne var: Deniz, Derinlik, Gece yolu, Kaset, Punk, Manga, Defter, Su altı, Neon şehir, Televizyon, Karanlık orman. Aura içinde S tuşuyla, listede "Aura" düğmesiyle değişir; listeye seçilen sahne o listeyle hatırlanır.
- Nakarat başlayınca pencere kendiliğinden Aura'ya geçer, bitince döner. Esc o şarkı için durdurur; Ayarlar'dan tamamen kapatılır.
- Poyraz, Lodos'un kendi karakteridir: punk sahnesi seçili listeye girince ekrandan süzülür.
- Sahnelerin bütün çizimleri `araclar/cizimler.py` ile üretilir, hazır görsel kullanılmaz.
- Parlamalar gözünü yorarsa alttaki "Parlama: tam" düğmesine bas.

## Kaynaktan derleme

Rust 1.95 veya üstüyle, bu klasörde `cargo build --release`.

## Dosyaların yeri

- Giriş bilgisi: `%APPDATA%\Lodos`. İçindeki `ayarlar.json` oturum anahtarını taşır, kimseyle paylaşma.
- Ses motoru ve önbellek: `%LOCALAPPDATA%\Lodos`

## Lisans

Kod [GPLv3](LICENSE) ile paylaşılır. Arayüz [Slint](https://slint.dev) ile yapıldı. Yazı tipleri DM Sans, Montserrat, Anton, Rubik Dirt, Bitter, Patrick Hand ve Bangers; hepsi OFL lisanslı, lisansları `ui/fonts` içinde. "Lodos Firtina", Bangers'ın küçük i harfi noktalı yapılmış hâlidir.

Lodos, Spotify ile bağlantılı değildir ve onun tarafından onaylanmamıştır.
