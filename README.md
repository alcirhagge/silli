# Silli

Acesso remoto **direto pela rede do provedor**: o vídeo, o mouse e o teclado vão de um PC ao outro
pelo caminho interno, sem depender da internet nem de servidor de terceiro no meio.

## Como funciona

- **`silli.exe`** — o app (Windows). A tela inicial mostra o **código** e a **senha** deste PC e um
  campo pra **acessar outro PC** por código. Com senha entra direto; sem senha, a pessoa do outro PC
  **aceita ou recusa** numa janela.
- **Descoberta local** — ao conectar por código, o app procura primeiro na mesma subrede IPv4
  (UDP 47801). Envia até duas consultas por subrede, sem anúncios periódicos. Só o PC com o código
  procurado responde, diretamente ao solicitante. A sessão mantém o acesso por senha ou aceite e a
  criptografia.
- **Ponto de encontro** (`crates/ponto`) — servidor leve (UDP 47900) usado para procurar o PC quando
  a tentativa local falha. Os anfitriões renovam seus registros para continuarem localizáveis de
  fora da LAN. O serviço avisa o PC acessado e a sessão segue diretamente entre os dois PCs. Roda em Docker.
- **Transporte** (`crates/transporte`) — UDP próprio: quadros em pacotes, FEC Reed-Solomon, entrega em
  ordem, controle de ritmo pelo **atraso** (não pela perda) e **criptografia** de cada pacote.

## Segurança

- Cada PC tem uma identidade **Ed25519**, registrada no ponto de encontro junto com o código: quem
  conecta confere que está falando com o PC certo (assinatura no aperto de mão).
- Chaves da sessão por **X25519 + HKDF-SHA256**; com senha, a senha entra na derivação (prova
  HMAC-SHA256, a senha nunca trafega).
- Todo pacote da sessão em **ChaCha20-Poly1305**, uma chave por sentido, com janela anti-repetição.
- 5 senhas erradas em 10 min bloqueiam o acesso por senha; todo acesso vai pra
  `%APPDATA%\Silli\acessos.log`.

## Crates

| crate | o que é |
|---|---|
| `tela` (binário `silli`) | o app: janela (egui), captura/compressão (ffmpeg provisório), decodificação direta (libavcodec), mouse/teclado, instalador |
| `transporte` | o protocolo de transporte e a criptografia |
| `ponto` | o ponto de encontro (servidor + protocolo) |
| `sonda` | mede latência/variação/perda/banda entre dois PCs |
| `trafego` | simula vídeo sobre o transporte e mede |

## Compilar

```
cargo build --release
cargo test --release
```

A captura usa DXGI Desktop Duplication e a compressão usa a libavcodec carregada pelo app. Ao lado do
`silli.exe` ficam as DLLs `avcodec-62`, `avutil-60`, `swresample-6` e `swscale-9` (build *shared* do
FFmpeg 8.1). Em desenvolvimento elas ficam em `ferramentas/ffmpeg-shared/bin` (fora do git). A ponte
C para os campos públicos das structs FFmpeg é compilada com `cc` e os cabeçalhos em
`ferramentas/ffmpeg-shared/include`.
## Instalar num PC

PowerShell **como Administrador**, na pasta com o `silli.exe` e as DLLs:

```
.\silli.exe instalar
```

Instala em `C:\Program Files\Silli`, abre sozinho no logon e mostra o código e a senha.
