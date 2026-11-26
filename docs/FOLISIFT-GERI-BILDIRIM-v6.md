# Folisift 0.24.0 — Altıncı Üretim Geri Bildirimi (v6, genişletilmiş)

**Tarih:** 25 Kasım 2026  
**Üretim tarihleri:** 15–25 Kasım 2026  
**Sürüm:** Folisift **0.24.0** · build **271** · MCP schema **19** · **41 tool**  
**Önceki rapor:** `FOLISIFT-GERI-BILDIRIM-v5.md` (0.23.2 / build 248)  
**Kapsam:** İki tam rehber (`veri-madenciligi`, `programlama`), 6 kaynaklı programlama dosyası, OCR’sız görsel kaynak, D2 palet geçişi, tablo taşması, TOC, kapsam ve anlamsal denetim.

---

## 0. Kısa hüküm

0.24.0’ın doğrulanmış hattı güçlü: kaynak analizi, BNF/gramer gibi yoğun metin akışları, D2 derleme, kapsam denetimi, audit ve MCP QA uçtan uca çalışıyor. Ancak **greenfield üretim, taranmış kaynaklar ve son layout doğrulaması** hâlâ insan müdahalesi gerektiriyor.

Bu turda Folisift dışında yazılan Python betikleri ve elle yapılan işler, ürünün mevcut hâlinde sadece “rahatsızlık” değil, **üretim sürecinin doğrudan parçası** oldu. En ciddi üç eşik:

1. `prepare_guide` yetersiz iskelet üretiyor; `source_scope`, bölüm üretimi ve audit temeli host’ta düzeltiliyor.
2. `audit --strict` tablonun sayfa altından taşmasını **görmedi**; kullanıcı görsel olarak fark etti. Bu P0 layout açığı.
3. Görsel/OCR kaynaklarda Folisift yalnızca PNG üretiyor; içeriği okumak ve transkripsiyon etmek hâlâ host işi.

**Puan: 8.7 / 10** (v5: 9.2 — matris genişledi; son layout ve greenfield açıkları puanı düşürdü).

**Dağılım: 24 PASS / 9 PARTIAL / 6 OPEN P0/P1.**

---

## 1. Üretilen PDF’ler ve son kanıt

| PDF | Sayfa | Kaynak | Coverage | Audit (strict) | D2 | Bookmark | TOC | SHA-256 (ilk 16) |
|---|---:|---|---|---|---:|---:|---:|---|
| `output/veri-madenciligi.pdf` | **36** | 1 PDF / 97 s. | 1–97 | pass, 0 issue | 14/14 | 78 | 13 | `2086c43d1acbf711` |
| `output/programlama.pdf` | **36** | 6 PDF / 568 s. | 6 kaynak, 568 s. | pass, 0 issue | 15/15 | 75 | 11 | `3c137d582f7a7647` |

Programlama kılavuzunda 44 terimlik 4 sütunlu sözlük, 25 dil grubunu kapsayan tek dil tablosu ve 11 çözülmüş soru vardır. Renk paleti `cobalt` + `technical` font.

---

## 2. Folisift dışında yapılan ekstra işler (“amelelik”)

Bu bölüm, kullanıcının istediği “üretim sürecini zorlaştıran, Folisift dışına atıp ekstra kod yazdıran durumlar” kaydıdır.

| İŞ | Neden gerekli | Host tarafı çözüm | Etki |
|---|---|---|---|
| `source_scope` yazma | `prepare_guide` yazmıyor; `build --check` sonradan hata veriyor | Frontmatter’a 6 kaynak aralığı elle eklendi | Greenfield ilk build’i kırıyor |
| Bölüm iskeleti kurma | Scaffold yalnızca ilk birkaç başlığı üretiyor | 36 sayfa host’ta yazıldı | Büyük emek; ürünün ana değerinden kopuk |
| `visual-audit.json` tohumlama | 143 görsel sayfa + 94 low-text sayfa birleşimi 164 entry istiyor; `seed` komutu yok | Python ile 164 entry üretildi | Elle JSON / hata riski |
| Low-text boşluğu doldurma | İlk audit 21 low-text page missing verdi | Python ile `describe` entry eklendi | Gate’i geçmek için uygulama |
| PUA karakter temizliği | Wingdings/özel font kodları `missing_glyphs:1` üretiyor | Python `replace` + Unicode normalizasyonu | Görsel hata, neden bilinmiyor |
| Eksik glif sayfasını bulma | Audit yalnızca `missing_glyphs: 1` diyor; sayfa/karakter vermiyor | PyMuPDF `rawdict` taraması eklendi (`\x00`, s.2) | Harici bağımlılık ve debug süresi |
| Tablo taşmasını bulma | `audit` sayfa altı taşmasını kaçırdı | `pdftoppm` + ImageMagick montage ile sayfa sayfa görsel denetim | Kullanıcı hatayı buldu; P0 |
| D2 spec üretme | 15 JSON spec elle yazılınca çok uzun/tekrarlı oldu | Python üretici betik yazıldı | Tekrar işi, şema sürümleme riski |
| Palet sonrası D2 rebuild | `styles restyle` diagram cache’ini değiştirmiyor | `diagram build --all --force` elle çalıştırıldı | İki adımlı zorunlu senkronizasyon |
| TOC link ekleme | Renderer TOC’u düz metin basıyor | `scripts/add_toc_links.py` + PyMuPDF yazıldı | PDF dışı post-process |
| TOC linkini tamir etme | PyMuPDF `/Type /Annot` yazmadı; viewer linki yok saydı | İkinci geçişte `xref_set_key` eklendi | “Link var ama çalışmıyor” sorunu |
| F bölümünü TOC’ye ekleme | Link regex ilk hâlde `A–E`, `B1–B5` ile sınırlıydı | Regex `A|B\d+|[C-F]` yapıldı | Host script kırılgan |
| Görsel kaynağı okuma | `sorucozum.pdf` metin katmanı yok | Yüksek DPI PNG + elle okuma | 11 sayfa manuel transkripsiyon |
| Görsel kaynağı kırpma | Yalnızca bazı sayfalarda candidate var; diğerlerine elle crop oranı girildi | `visual_decision --crop` kullanıldı | Zaman alıcı, ölçek hatası riski |
| Dil tablosunu birleştirme | Aynı dil farklı tablolarda tekrar ediyordu | Python ile satır/kolon dönüşümü | Tek tabloyu elle sıkıştırmak gerekti |
| Plan hash/boyut güncelleme | Her rebuild PDF’yi değiştiriyor | Python `replace` | İnsan hatası riski |
| Anlamsal denetim okuma | Model2Vec konu etiketleri slayt başlıklarıyla gürültülü | CLI `topics`, MCP `links read`, `graph explain` elle yorumlandı | Otomatik anlam denetimi değil |

**Sonuç:** Mevcut Folisift, içerik yazarına “kaynakları çöz, şema üret, audit at” diyen bir çatı; ancak **iskelet, görsel tohumlama, linkleme, son layout doğrulama ve OCR** hâlâ host’ta. Bu durum “tek tıkla PDF” vaadini zayıflatıyor.

---

## 3. Açık sorunlar — P0/P1

### F6-01 · P0 · `prepare_guide` yetersiz greenfield çıktısı

**Gözlenen:** `prepare_guide` `guides/programlama/` oluşturuyor; fakat:

- `audit: null`
- `source_scope` yok
- 6 kaynağın 118 başlığından yalnızca ilk başlıktan bölüm çıkıyor
- Her yeni bölüm “Bu bölüm kaynaktan yazılacaktır.” ile dolu
- `guide.md` yaklaşık 596 satır, çoğu placeholder

**Hata:**

```text
revision/organiser frontmatter must declare source_scope, e.g. "PD2:26-29"
```

**Workaround:** `source_scope` elle yaz, bütün bölümleri host’ta kur, 36 sayfalık içeriği host’ta yaz.

**Beklenen:** `prepare_guide`, kaynak başlıklarını kümeler ve `source_scope` ile birlikte A/B/C/D/E iskeletini üretmeli; placeholder’lar makine-okunur `<!-- TODO -->` olmalı.

**Kabul kriteri:** 6 kaynaklı bir probe’da ilk `build --check` yalnızca içerik eksikliği vermeli; `source_scope` ve iskelet hataları vermemeli.

### F6-02 · P0 · Layout audit tablo taşmasını kaçırdı

**Gözlenen:** Programlama dil tablosu son satırları sayfa altından çıkıp footer ile çakıştı; `overflow_pages: []`, `content_box_pages: []`, `passed: true`. Hata yalnızca 150 DPI sayfa görüntüsünde görüldü.

**Önemli ayrıntı:** `audit --strict` başarılı rapor verirken PDF gerçekten bozuktu. Bu, kullanıcının “kusursuz” beklentisi açısından en ciddi açık.

**Workaround:** `pdftoppm -r 150` + sayfa sayfa görsel kontrol; tabloyu sıkıştır.

**Beklenen:** Audit, tablo hücrelerinin body box’a taşan kısmını ve footer ile çakışan text/image bloğunu tespit etmeli; `table_overflow_pages` ya da `content_box_pages` içine yazmalı.

**Kabul kriteri:** Bilinçli olarak uzatılmış tablo `audit --strict`’ta **fail** olmalı; düzeltilince **pass** olmalı.

### F6-03 · P0 · OCR/vision kapalı, taranmış kaynaklar elle okunuyor

**Gözlenen:** `sorucozum.pdf` 11 sayfa, 0 kelime, `ocr.needed:true`, `pages_ocr:0`. `render_pages` PNG üretiyor; içerik okuma yok. Sistemde yalnızca İngilizce Tesseract var.

**Workaround:** Yüksek DPI render + modelin görsel okuması; 4 transkripsiyon hatası bu şekilde düzeltildi.

**Beklenen:** `visual_read` / OCR bridge; `source_insights` `manual_review:true` derken MCP kullanıcısına hazır render/okuma akışı sunmalı.

**Kabul kriteri:** Metinsiz bir 3 sayfalık Türkçe tarama, `visual_read` ile sayfa başına metin + bbox üretmeli; hata oranı ölçülebmeli.

### F6-04 · P1 · `source_scope` hem gizli hem katı

**Gözlenen:** Scope yoksa hata var; scope varsa aralıktaki **her sayfa** en az bir kez atıflanmalı. 568 sayfalık kaynakta bu, içerik yazarına büyük yük getiriyor.

**Workaround:** E.1’de şu tek cümle eklendi:

```text
[pd1, s. 1–87], [pd2, s. 1–97], … [sorucozum, s. 1–11]
```

**Beklenen:** Scope, “kapsam beyanı” ile “her sayfa gövdede ayrıca anlatılacak” gerekliliğini ayırmalı; kapsam cümlesi otomatik üretilmeli.

### F6-05 · P1 · `visual_audit seed` / bulk API yok

**Gözlenen:** İlk gate:

```text
0 low-text missing, 0 figure/table missing, 38 unresolved
```

Sonra:

```text
21 low-text missing, 0 figure/table missing, 0 unresolved
```

Aday manifestosu 143 sayfa, inventory 94 low-text sayfa; birleşim 164 entry. Host Python ile üretildi.

**Beklenen:** `visual_audit seed --guide <slug>` veya MCP `visual_audit(action:"seed")`; eksik low-text sayfaları `describe`, figür sayfaları `describe/native_table` ile doldursun.

### F6-06 · P1 · `visual_candidates --write` tek dosyayı overwrite ediyor

**Gözlenen:** Altı kaynak için eşzamanlı MCP çağrısı `data/visual-candidates.json` içinde son yazanı bıraktı; `pd4`, `pd5`, `sorucozum` sayfa sayıları eksik kaldı.

**Workaround:** Çağrıları sıraya alma; tek manifest.

**Beklenen:** Kaynak başına manifest + birleşik endeks; ya da atomik append.

### F6-07 · P1 · D2 tema değişimi ile cache senkron değil

**Gözlenen:** `styles restyle --palette cobalt --fonts technical` başarılı; D2 asset’leri eski temada kaldı. Build:

```text
diagram "ayristirma-iki-yon" was built with a different palette/font theme
```

**Workaround:** `diagram build --all --force`.

**Beklenen:** Restyle, ilgili D2 asset’leri otomatik geçersiz kılıp yeniden derlemeli; en azından `restyle --rebuild-diagrams` seçeneği.

### F6-08 · P1 · D2’de kaçış ve uzun diyagram varsayılanları

**Gözlenen:**

- `$` etiketi → `substitutions must begin on {`
- `dil-soy-agaci` → `estimated height 545 mm exceeds 267 mm`
- `allow_page_span:true` ve label değişikliği gerekti

**Beklenen:** D2 yazıcı `$`, `[]`, `{}` etiketlerini otomatik quote etmeli; uzun `flow` için otomatik `allow_page_span` veya width küçültme.

### F6-09 · P1 · Eksik glif teşhisi yetersiz

**Gözlenen:** `issues: ["missing glyphs: 1"]`; sayfa, karakter ve font yok. PyMuPDF `rawdict` ile `\x00`’ın sayfa 2’de olduğu bulundu.

**Beklenen:** `missing_glyph_details: [{page, codepoint, font, snippet}]`.

### F6-10 · P1 · Chapter-opener split yanlış pozitifi

**Gözlenen:** Diagram-ağırlıklı içerik sayfaları `PageRole::ChapterOpener` sayıldı; iki ardışık sayfa için:

```text
possible chapter opener split across pages: [13]
```

**Workaround:** Diagram sayfasına metin ekleyerek `chars >= 600` yapmak.

**Beklenen:** Görsel sayfalar bu tespitte elenmeli; `chapter` başlangıç bloğu izlenmeli, rol tahmini değil.

---

## 4. P2/P3 ürün eksikleri

### F6-11 · P2 · TOC linkleri renderer tarafından üretilmiyor

Renderer TOC satırlarını düz metin basıyor. Host PyMuPDF scripti gerekti. Ayrıca:

- `/Type /Annot` eksikliği bazı viewer’larda linki yok saydı
- regex `B1–B5` / `A–E` olduğu için F bölümü kaçtı
- her rebuild linkleri sildi

**Beklenen:** `::: toc` named destination üretmeli; host post-process olmamalı.

### F6-12 · P2 · Kaynak font kodları normalize edilmiyor

Slaytlardan gelen `\uf071`, `\uf0de`, `\uf0ae`, `\uf06c` gibi PUA karakterler rehbere taşınıp eksik glif üretti.

**Beklenen:** `analyze_source`/`read_source` çıktısında PUA map veya NFKC normalizasyonu; uyarı + önerilen Unicode karşılık.

### F6-13 · P2 · Model2Vec konu etiketleri gürültülü

`source_topics --k 12` `method: model2vec` ile 5 küme üretti; etiketler:

- `1.1 Programlama Dilleri Kavramlarını`
- `1957 - FORTRAN 1959 - COBOL, ALGOL 1962 - SIMULA`
- `6 term → factor term' …`

Slayt başlıkları cümle değil; Model2Vec doğru kümeliyor ama insan okunur etiket üretmiyor.

**Beklenen:** LLM’siz, TF-IDF/term özetiyle otomatik konu adı üretimi; legacy simge temizliği.

### F6-14 · P2 · Semantic links section API’si başlıkla çalışmıyor

`links read section="B6.4 Bağlama kavramı ve zamanları"` boş döndü. Section ID’leri `pd5:p75:s100` biçiminde; kullanıcı başlığı doğrudan veremiyor.

**Beklenen:** Başlık veya `source:section` alias’ı çözümleme.

### F6-15 · P2 · `claims` / `verify_citations` gürültülü

224 iddianın 57’si “missing citation”; çoğu liste maddesi. `verify_citations` doğru atıfları düşük lexical overlap nedeniyle `verified:false` sayıyor.

**Beklenen:** Liste maddelerinde önceki cümle atfını devral; Model2Vec benzerliğini ikinci sinyal olarak kullan.

### F6-16 · P2 · Gruplu tablo desteği yok

Kategori başlığını tabloda boş sütunlarla yazmak zorunda kaldık; satırlar uzayınca da taşma oldu.

**Beklenen:** `::: table groups="..."` veya satır tipi `group`; grup satırı otomatik full-width tint olsun.

### F6-17 · P3 · `guide_plan` kaynak sayfası boşluğu

105 bölümden 78’inde `source_pages_unknown:true`; çoğu slayt başlığı zayıf olduğu için otomatik eşleşme düşük.

**Beklenen:** `review` akışı; kullanıcı 3–5 aday sayfa arasından seçsin.

### F6-18 · P3 · `::: pagebreak` kapanış hatasının teşhisi zayıf

`::: pagebreak\n:::` yazınca:

```text
closing ::: without an opening directive
```

Dokümanda tek satır yazılması gerektiği yazıyor ama hata bunu söylemiyor.

**Beklenen:** `pagebreak` kapanışı otomatik yok sayılsın veya `pagebreak does not take a closing directive` denmeli.

### F6-19 · P3 · Build gate’leri tek tek erken çıkıyor

`build --check` bir hata verdiğinde sonraki gate’ler çalışmıyor. Her düzeltmede yeni hata ile karşılaşıldı: underfill → visual → coverage → page budget → audit.

**Beklenen:** `build --check --all-gates` seçeneği; bütün hataları tek raporda toplasın.

---

## 5. Çalışan güçlü yüzey

| Alan | Kanıt |
|---|---|
| Kaynak analizi | 6 PDF / 568 sayfa / 31.476 kelime / 94 low-text |
| Aramayı okuma | `read_source`, `search_source`, `citation_snippet` |
| Belge grafı | 6.238 düğüm, 10.740 kenar |
| Semantic links | Model2Vec `potion-multilingual-128M-int8`, 153 bağlantı |
| Topics | `method:model2vec`, imza `22e41afd…` |
| Görsel karar | 164 entry; 15 redraw, 48 native_table, 101 describe |
| D2 | 15/15 validate + build + status, 0 uyarı |
| Kapsam | 6 kaynak, `check_coverage passed:true` |
| Audit | 36 sayfa, 75 bookmark, 0 issue, 0 missing glyph (düzeltilmiş hâlde) |
| Palet | `styles restyle` doğru renk/font uyguladı; D2 force ile senkronlandı |
| MCP | 41 tool’un büyük çoğunluğu bu üretimde kullanıldı |

---

## 6. Ürün yol haritası önerisi

### 0.25.0 — “kusursuz çıktı” minimum seti

1. `prepare_guide`: çok kaynaklı bölüm iskeleti + otomatik `source_scope`.
2. `visual_audit seed`: low-text/figure union otomasyonu.
3. Layout audit: tablo/footer taşması tespiti + missing glyph detayları.
4. `styles restyle`: otomatik D2 rebuild.
5. `::: toc`: native internal links, `/Type /Annot` dahil.
6. `table groups`: kategori satırları ve satır taşma koruması.

### 0.26.0 — “görsel kaynak” minimum seti

1. `visual_read` / OCR bridge (Türkçe).
2. Görsel kaynaktan otomatik tablo/ağaç önerisi.
3. `embed_crop` yalnızca gerçekten görsel olmayan veri için önerilsin.
4. Model2Vec konu adları ve section alias çözümü.

### 0.27.0 — “anlamsal denetim” minimum seti

1. `verify_citations` + Model2Vec ikinci skor.
2. Liste atfı devralma.
3. Graph path/explain çıktısını rehber başlıklarına bağlama.
4. Kavramsal çelişki uyarısı (ör. statik/dinamik kapsam tanımı).

---

## 7. Son hüküm

Folisift’in çekirdeği iyi: kaynak çözümleme, gramer, D2 ve audit temelleri sağlam. Ancak bu iki üretimde **host tarafına kaçan iş miktarı**, ürünün “agent tek başına kusursuz PDF üretsin” hedefi için fazla yüksek.

10/10 için kritik üç şey şudur:

1. **Greenfield iskeleti gerçekten üretmek.**
2. **Görsel/OCR kaynağı okumak.**
3. **Sayfa taşmasını audit’te yakalamak.**

Bunlar olmadan `audit --strict passed:true` raporu, PDF’nin gerçekten kusursuz olduğuna dair yeterli güvence vermiyor.

**Puan: 8.7 / 10.**
