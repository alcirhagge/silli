# silli — instruções do projeto

## Identidade visual

- A referência é o kit em `silli/` (identidade de 09/12/2026, "Duas telas, um caminho", criada pelo agente 2
  a pedido do Alcir): `conceito.md`, `componentes.md` e **`tokens.json`, a fonte da verdade das cores e medidas**;
  marca em `silli/marca`, ícones do app em `silli/icones`, fontes em `silli/fontes` (Barlow para a interface,
  Space Mono para os códigos, Lucide, licença ISC, para os ícones; só os usados, listados em
  `silli/icones-usados.json`). Escreva **silli** em minúsculas nos textos da interface.
- Grafite e âmbar no escuro, papel mineral no claro. O âmbar é só do gesto principal; verde = conectado,
  vermelho = interrompido/encerrar, sempre com rótulo ou ícone. O mascote antigo saiu.
- Cores, letras, medidas e componentes ficam **num lugar só** em cada app:
  - Windows: `crates/tela/src/tema.rs` (as telas ficam em `telas.rs` e `conexoes.rs`); o teste
    `cores_sao_as_do_kit` confere as paletas contra `silli/tokens.json`;
  - Android: `Visual.kt` (o celular usa o modo escuro; as cores do tema do sistema ficam em
    `res/values/estilo.xml`).
- Tela nova usa essas peças. Se faltar uma, ela entra no tema, não na tela. Ícone em botão:
  `.icone(tema::icone::X)` (Windows) e `.icone(Visual.Icone.X)` (Android); ícone novo entra em
  `silli/icones-usados.json` e o kit é refeito.
- No Windows, as medidas são de mesa (pedido do Alcir em 01/12/2026, "parece que tá pra celular"):
  controles de 36 px, letras de 14 px, títulos de 20 px e cartões com borda de 1 px. O **modo escuro é o
  padrão**, com o botão de sol/lua na barra de cima. Cores sempre por `tema::cor()` (paleta do modo atual).
  O Android usa 48 dp.
- Tela inicial do Windows (direção "código", escolhida pelo Alcir em 09/12/2026; desenho e medidas em
  `silli/espec-desktop.md`): o cartão "Este PC" com o código grande (Space Mono, traço âmbar sob cada grupo) e o
  selo de estado, e "Acessar outra tela" ao lado, sem cartão; embaixo, as conexões salvas em cartões com prévia
  (3 colunas até 1040 px, 4 acima, 2 na janela estreita) e as pastas em abas. Senha, atualizações, atalhos e
  "Sair" ficam em **Configurações** (Preferências e Sobre lado a lado).
- Os estados vêm de eventos reais: `Tentativa` (Windows, em `main.rs`) e `Motivo` (Android, em
  `crates/movel/src/motor.rs`). Não deduza o estado pelo texto do aviso; a exceção é a senha errada
  no Windows, comparada com `aperto::texto_resposta`.
- A imagem remota e o cursor não recebem cor, filtro nem animação. A área em volta da imagem é preta.
- Não edite à mão o que vem do kit: `res/drawable/icone*.xml` e `res/drawable/logo.xml` no Android saem de
  `android/ferramentas/svg_para_vetor.py`, e `res/font/*` são cópias de `silli/fontes`.

## Conferir as telas do Windows

Sem roubar o foco (a janela abre fora dos monitores) e com dados inventados, em 360 e 1280 px:

    $env:SILLI_TESTE_FOTOS = 'pasta'; cargo test -p silli fotos_da_tela -- --ignored

Os testes de `tema.rs` conferem as cores do kit, o contraste, as medidas e a navegação por Tab.
