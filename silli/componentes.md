# Componentes do silli

As medidas são pixels de interface no Windows e dp no Android. Texto Android em sp. O corpo desktop mede 14/20, os títulos medem 20/24 e o código deste PC usa Space Mono 36/46. Todos os controles usuais têm 36 px no Windows e área tocável de ao menos 48 × 48 dp no Android. Expanda a área tocável sem sobrepor dois alvos vizinhos. O ícone típico tem 18 px em uma grade de 24, traço 1,75, pontas e junções arredondadas. A iconografia de interface dos alvos é autoral.

## Gramática de estados

| Estado | Regra |
| --- | --- |
| Normal | Use os papéis da peça. Bordas decorativas usam `borda`. O limite necessário para identificar um controle usa `contorno`. |
| Hover | Use a cor de hover da peça com mouse ou outro ponteiro compatível. Mantenha o contorno. |
| Pressionado | Use a cor pressionada da peça. Reduza em 1 px o relevo da tecla. Toques fora do alvo cancelam a ação quando cabível. |
| Foco | Anel `foco` de 2 px com afastamento de 2 px sobre a superfície estável. Tab segue a ordem visual. Sobre vídeo, use separação opaca e as linhas clara e escura do controle. |
| Desligado | Para controle indisponível, use `indisponivel` e `indisponivel_texto` com contorno identificável. Marcação desligada em caixas e interruptores continua ativa e usa `campo`. |
| Carregando | Preserve dimensões e rótulo compreensível. Troque o ícone por progresso de mesmo tamanho e impeça envios em duplicidade. Mantenha o foco no fluxo. Com movimento reduzido, use ícone estático e rótulo persistente. |

## Ações, entradas e seleção

| Peça | Construção e variações |
| --- | --- |
| Botão principal | `principal` com `principal_texto`, raio 7. Ícone alinhado à ação, intervalo 8. Hover `principal_hover`; pressionado `principal_pressionado`. “Conectando…” ocupa a largura reservada ao botão. |
| Botão secundário | `campo`, `texto` e `contorno`. Hover e pressionado usam `secundario_hover` e `secundario_pressionado`. Na variante sem contorno use ícone e rótulo, ou ícone em alvo com nome acessível. |
| Botão de perigo | `perigo_fundo` e `erro`. Use `perigo_hover` e `perigo_pressionado` no gesto. “Encerrar sessão” tem ícone e rótulo. Preserve o rótulo durante a ação pendente. |
| Tecla | Raio 6, 1 px de contorno e relevo de 2 px. Use `relevo`, `texto` e `tecla_relevo`. Hover usa a cor secundária de hover. Pressionado usa `selecao` e relevo de 1 px. Modificadores retidos têm marca de seleção e estado anunciado. Uma tecla inutilizável recebe o estado indisponível comum. |
| Campo de texto | Rótulo visível acima, `campo`, `texto` e `contorno`, raio 7. Placeholder em `suave`. No hover use `secundario_hover` enquanto vazio e sem foco. Ao editar preserve `campo` e mostre anel de foco. Erro usa texto de erro adjacente e contorno `erro`. A espera de envio pode deixar o campo somente leitura, com o valor visível. |
| Caixa de marcar | Caixa visual de 18 × 18 no início do rótulo. Desmarcada, contorno e `campo`. Marcada, `principal` e o visto em `principal_texto`. A área inteira do rótulo recebe foco e clique ou toque. |
| Interruptor | Trilha de 36 × 20 em `campo` com `contorno`; botão circular em `suave`. Ativo, a trilha vira `principal` e o botão `principal_texto` muda de lado. Hover e pressionado seguem os estados do preenchimento. Se houver confirmação assíncrona, mantenha o estado anterior até a resposta. |
| Cartão de conexão salva | Mesmo alinhamento e altura dentro da pasta. Miniatura 94 × 62 no Windows e 76 × 106 no alvo Android, com recorte central e sem texto sobre a foto. Nome em 600, código em Space Mono e ação em coluna própria. Sem prévia, use monitor sobre `destaque`. Hover e pressionado da linha só quando ela própria for acionável. Foco vai a cada ação. A tentativa em curso aparece na linha que a iniciou, e as ações conflitantes ficam indisponíveis. |

O código entra com nove dígitos. Espaços inseridos entre os grupos são formatação visual e não alteram o valor copiado. “Lembrar” ganha rótulo completo para tecnologia assistiva. Na entrada vazia, indique a ação e deixe o produto validar o formato no envio. A opção de mostrar senha recebe rótulo de estado e mantém o foco.

## Estado, menu e mensagens

| Peça | Construção e comportamento |
| --- | --- |
| Chip conectado | `conectado` sobre `conectado_fundo` com ponto sólido e rótulo “Conectado”. |
| Chip conectando | `aviso` sobre `aviso_fundo` com ícone de progresso e “Conectando…”. Use as durações dos tokens. |
| Chip interrompido | `erro` sobre `perigo_fundo` com ícone de interrupção e “Interrompido”. Chips informativos ficam fora da ordem de foco. |
| Menu | Superfície opaca com contorno, raio 12 e elevação flutuante. Linha em `superficie`, hover em `secundario_hover`, pressão em `secundario_pressionado`. Seleção em `selecao` com visto. Itens indisponíveis têm rótulo legível e sem ação. Aplique setas, Enter e Esc. Devolva foco à origem ao fechar. |
| Diálogo | Superfície opaca, intervalo de 16 a 24 e elevação modal. Prenda o foco enquanto aberto e devolva à origem no fechamento. Em pedido de acesso, foco inicial em “Recusar”, depois “Aceitar”; Expiração fecha o pedido e mantém feedback legível. Use `veu` somente sobre interface local. |
| Aviso (toast) | Superfície opaca com ícone semântico, texto e, se houver, fechar ou ação secundária. Sucesso usa `conectado`, atenção usa `aviso`, falha usa `erro`. Anuncie o conteúdo uma vez. Preserve avisos acionáveis até ação ou fechamento. A transição de entrada dura 180 ms, ou 0 ms com movimento reduzido. |

## Sessão

Mapeie a preferência de tema de cada app para a paleta inteira. O escuro é o valor inicial. Os papéis fixos do ícone, das barras pretas da sessão e do controle gamer são compartilhados pelos dois temas.

- **Barra do Windows.** Superfície opaca de 64 px, ancorada no topo, com nome e estado à esquerda. Ações à direita na ordem Chat, Arquivos, Som, Monitor, Qualidade, Tela cheia, Mais, Encerrar sessão. Abertura de menu usa estado selecionado e mantém posição do acionador. Som desligado usa ícone com corte e nome acessível. No menu Qualidade, o visto sinaliza a qualidade confirmada, e a tentativa pendente tem rótulo de progresso. O conteúdo abaixo ocupa o quadro disponível com barras pretas, preservando proporção, pixel e cursor da sessão.
- **Lingueta e gaveta Android.** Visual de 30 × 60 dp colado à borda direita, alvo invisível ampliado a 48 × 64. A seta indica a direção; a lingueta acompanha a borda da gaveta e muda de orientação. A gaveta de 528 dp no alvo deitado usa duas colunas. Em largura disponível menor use uma coluna de até 310 dp com rolagem, rótulos de seção e controles de 48 dp. Mouse usa seleção única; Ações mostra atalhos; Imagem e Opções guardam os ajustes; o rodapé traz Ajuda e Encerrar. Exponha o estado expandido. Voltar fecha a gaveta e devolve foco à lingueta. A parte descoberta do vídeo mantém a mesma exposição e posição.
- **Painel de teclas Android.** Painel opaco na base. Deixe espaço para 12 teclas de função em uma linha no alvo deitado e agrupe teclas de navegação e modificadores na segunda. Em largura menor que a grade, role os grupos horizontalmente e mantenha 48 dp por tecla. Diferencie toque momentâneo de modificador retido. Ao fechar ou desconectar, libere todas as teclas.
- **Modo gamer Android.** Use os dois sticks, D-pad, ABXY, LB/RB, LT/RT, L3/R3, Voltar e Iniciar. Priorize a área central livre. Empregue fundo opaco apenas nas formas dos controles, contorno `gamer_contorno` e linhas externa preta e interna branca nas bordas que cruzam a imagem. Cada botão traz letra ou pictograma e o conjunto ABXY tem as quatro cores próprias. Toque ativo usa `gamer_ativo` com `gamer_ativo_texto`; sticks deslocam a cabeça e preservam o limite tocável. Mantenha alvos de 48 dp separados e dedos simultâneos. Ao sair ou perder a janela, volte todos os controles ao neutro. A área de vídeo inteira mantém os pixels originais. O corte da gaveta, oclusão pelo teclado e a sobreposição do controle pertencem à camada local.

## Contraste

`tokens.json` lista as razões verificadas em `contraste_wcag`. A razão usa luminância relativa sRGB com a fórmula WCAG, sem arredondamento para decidir aprovação. O texto, os valores e os estados indisponíveis atingem 4,5:1. Contornos de controle, marcas necessárias e foco atingem 3:1. `borda` e `rota_decorativa` sinalizam estrutura ou ornamentação; use `contorno` quando a separação identifica um controle. As legendas da imagem e os botões do controle têm superfícies opacas conhecidas. As duas linhas preta e branca do overlay formam um par de 21:1, e a linha interna do controle é medida contra seu fundo opaco. Em fundos claros o anel escuro continua identificável e em fundos escuros a linha clara preserva a borda. `#RRGGBBAA` codifica tokens translúcidos.
