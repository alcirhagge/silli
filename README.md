<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="silli/marca/logo-escura.svg">
    <img src="silli/marca/logo-clara.svg" alt="silli" width="260">
  </picture>
</p>

<p align="center">
  <b>Acesso remoto direto entre PCs, feito em Rust.</b><br>
  Vídeo, mouse e teclado vão de um computador ao outro pelo caminho mais curto,
  cifrados de ponta a ponta, sem servidor de terceiros no meio.
</p>

<p align="center">
  <a href="https://darkrevove.cloud/silli/">Baixar para Windows e Android</a>
</p>

![Tela inicial do silli no modo escuro](docs/telas/inicial-escuro.png)

## O que ele faz

- **Acessar outro PC pelo código.** Cada computador tem um código de 9 números. Com a senha do
  outro PC, a sessão abre direto; sem senha, a pessoa do outro lado aceita ou recusa.
- **Conexões salvas** com prévia do papel de parede do outro PC (nunca um print da tela), nome
  próprio e pastas.
- **Qualidade da imagem** escolhida por quem acessa: Máxima, Alta, Média ou Econômica.
- **Durante a sessão:** tela cheia, troca de monitor, captura do mouse, chat, envio de arquivos,
  áudio do outro PC, texto copiado sincronizado e Ctrl+Alt+Del.
- **Funciona fora da rede local:** se a conexão direta não abrir (NAT de operadora, 4G/5G, VPN), o
  ponto de encontro repassa os pacotes, que continuam cifrados de ponta a ponta.
- **Atualização sozinha:** o app confere um manifesto assinado (Ed25519) e só instala o que a chave
  embutida aprova.
- **Modo escuro e claro**, e um app para **Android** que acessa os PCs.

| Modo claro | Configurações | Sessão |
|---|---|---|
| ![Modo claro](docs/telas/inicial-claro.png) | ![Configurações](docs/telas/configuracoes.png) | ![Barra da sessão com o menu Mais aberto](docs/telas/sessao.png) |

## Como funciona

```
 PC que acessa ───────────── caminho direto (UDP, cifrado) ─────────────► PC acessado
        │                                                                     │
        └──────── ponto de encontro: acha o PC pelo código e, se a ───────────┘
                  conexão direta falhar, repassa os pacotes cifrados
```

- **Descoberta local:** ao conectar por código, o app procura primeiro na mesma subrede IPv4
  (UDP 47801). Só o PC com aquele código responde.
- **Ponto de encontro** (`crates/ponto`, UDP 47900): servidor leve, em Docker. Os PCs se registram com
  o código e a identidade; quem conecta pede o endereço do outro e os dois abrem o caminho direto.
- **Caminho reserva** (`crates/ponto/src/retransmissor.rs`): se a conexão direta não abrir em 2 s, o
  ponto de encontro repassa os pacotes. Ele não tem as chaves da sessão.
- **Transporte próprio** (`crates/transporte`): quadros em pacotes UDP, correção de erros
  Reed-Solomon, entrega em ordem e ritmo controlado pelo **atraso** (não pela perda).
- **Vídeo:** captura pela DXGI Desktop Duplication, compressão H.264 pela libavcodec (com a placa de
  vídeo quando dá) e decodificação direta para a tela.

## Segurança

- Cada PC tem uma identidade **Ed25519**, registrada no ponto de encontro junto com o código. Quem
  conecta confere a assinatura no aperto de mão.
- Chaves da sessão por **X25519 + HKDF-SHA256**. Com senha, ela entra na derivação (prova
  HMAC-SHA256); a senha nunca trafega.
- Cada pacote vai cifrado em **ChaCha20-Poly1305**, com uma chave por sentido e janela contra
  repetição.
- 5 senhas erradas em 10 minutos bloqueiam o acesso por senha. Todo acesso fica registrado em
  `%APPDATA%\Silli\acessos.log`.
- A senha lembrada fica protegida pelo Windows (DPAPI): só o mesmo usuário, no mesmo PC, consegue usar.

## Estrutura

| Pasta | O que é |
|---|---|
| `crates/tela` (binário `silli`) | o app do Windows: janela (egui), captura, compressão, decodificação, mouse e teclado, serviço e atualização |
| `crates/transporte` | o protocolo de transporte e a criptografia |
| `crates/ponto` | o ponto de encontro e o repasse (servidor + protocolo) |
| `crates/movel` | o núcleo do app Android em Rust (conexão, criptografia e entrada) |
| `android/` | o app Android: telas, gestos e vídeo (MediaCodec) em Kotlin, sem bibliotecas externas |
| `crates/sonda`, `crates/trafego` | ferramentas para medir a rede e simular vídeo sobre o transporte |
| `installer/` | o instalador do Windows (Inno Setup) |
| `silli/` | identidade visual: marca, ícones, `tokens.json` (cores e medidas), fontes (Barlow e Space Mono, licença OFL; ícones Lucide, ISC) e o conceito |

## Compilar

Windows, com Rust estável:

```
cargo build --release
cargo test
```

O app carrega as DLLs do FFmpeg 8.1 (*shared*): `avcodec-62`, `avutil-60`, `swresample-6` e
`swscale-9`, ao lado do `silli.exe`. Em desenvolvimento, elas e os cabeçalhos ficam em
`ferramentas/ffmpeg-shared/` (fora do git). A ponte em C para as structs do FFmpeg é compilada com `cc`.

Fotos da tela, sem abrir janela na frente e com dados inventados:

```
$env:SILLI_TESTE_FOTOS = 'pasta'; cargo test -p silli fotos_da_tela -- --ignored
```

### Instalar num PC

Pelo [instalador](https://darkrevove.cloud/silli/), ou no PowerShell **como Administrador**, na pasta
com o `silli.exe` e as DLLs:

```
.\silli.exe instalar
```

Instala em `C:\Program Files\Silli`, registra o serviço e abre sozinho no logon.

### Ponto de encontro

```
cargo run --release -p silli-ponto -- --publico <IPv4 do servidor>
```

### App Android

- `android\compilar.ps1` gera a versão de teste, que fala só com o PC simulado em `10.0.2.2:47950`.
- `android\compilar.ps1 -Release` gera a versão publicada. A variável `SILLI_ANDROID_ASSINATURA`
  aponta para o `.properties` da chave (`arquivo`, `alias`, `senha`), que fica fora do repositório.
- PC simulado para testes:
  `cargo run --release -p silli-movel --example pc_simulado --features simulador -- video.h264 1280 720`

## Visual

O kit em `silli/` define a marca, as cores (`tokens.json`), as letras e os componentes
(`componentes.md`); a ideia por trás está em `conceito.md`. As peças ficam em `crates/tela/src/tema.rs`
(Windows) e em `Visual.kt` (Android); as regras para telas novas estão no `CLAUDE.md`.
