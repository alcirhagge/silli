# silli — instruções do projeto

## Identidade visual

- A referência é `silli-manual-claude-code.pdf` (medidas, componentes e estados) e o kit em `silli/`
  (cores, marca, ícones, fontes e guia). Escreva **silli** em minúsculas nos textos da interface.
- Cores, letras, medidas e componentes ficam **num lugar só** em cada app:
  - Windows: `crates/tela/src/tema.rs` (as telas ficam em `telas.rs` e `conexoes.rs`);
  - Android: `Visual.kt` (as cores do tema do sistema ficam em `res/values/estilo.xml`).
- Tela nova usa essas peças. Se faltar uma, ela entra no tema, não na tela.
- Os estados vêm de eventos reais: `Tentativa` (Windows, em `main.rs`) e `Motivo` (Android, em
  `crates/movel/src/motor.rs`). Não deduza o estado pelo texto do aviso; a exceção é a senha errada
  no Windows, comparada com `aperto::texto_resposta`.
- A imagem remota e o cursor não recebem cor, filtro nem animação. A área em volta da imagem é preta.
- Não edite à mão o que vem do kit: `res/drawable/icone*.xml`, `res/drawable/logo_clara.xml` e
  `res/font/*` no Android são conversões ou cópias dos arquivos de `silli/`.

## Conferir as telas do Windows

Sem roubar o foco (a janela abre fora dos monitores) e com dados inventados, em 360 e 1280 px:

    $env:SILLI_TESTE_FOTOS = 'pasta'; cargo test -p silli fotos_da_tela -- --ignored

Os testes de `tema.rs` conferem as cores do kit, o contraste, as medidas e a navegação por Tab.
