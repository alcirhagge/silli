# silli para Windows · especificação final

Direção escolhida por Alcir no Brief 5, “Código em primeiro plano”. Os alvos usam a mesma composição em ambos os temas. As medidas a seguir são pixels lógicos da **área cliente**. Em egui, correspondem a pontos antes da multiplicação por `pixels_per_point`. Em 100% de escala, um ponto equivale a um pixel. O retângulo de 1280 × 760 começa na barra do app. O Windows fornece a decoração nativa e calcula sua altura para o DPI, o tema e o estado da janela. Em eframe, use `ViewportBuilder::default().with_decorations(true).with_title("silli")` e configure a dimensão cliente com `with_inner_size`. [Alvos HTML e PNG](ENTREGA.md) · [Viewport em egui 0.37.0](https://docs.rs/egui/0.37.0/egui/viewport/struct.ViewportBuilder.html#method.with_decorations)

## 1. Tokens, tipografia e interação

O [tokens.json](tokens.json) mantém os papéis de cor da identidade e acrescenta quatro tokens por tema. Atualiza `medidas.windows` para a barra, placa, campos e cartões e reúne a escala tipográfica final em `tipografia.desktop`. Os valores compartilhados com o Android continuam no mesmo catálogo. [Identidade](../../identidade/tokens.json)

| Token novo | Escuro | Claro | Uso |
| --- | --- | --- | --- |
| `placa_inicio` | `#282B2D` | `#F8EBD3` | Extremo quente da placa Este PC e dos cabeçalhos de Configurações |
| `placa_final` | `#191E25` | `#FAF7EE` | Extremo neutro e preenchimento de base |
| `placa_borda` | `#504439` | `#D6B88E` | Contorno estrutural da placa |
| `codigo_filete` | `#826143` | `#B98251` | Sublinhado decorativo dos três grupos |

Carregue os três TTF da identidade e a fonte Lucide da entrega. Registre famílias distintas para Barlow 400, Barlow 600, Space Mono e Lucide. Use Barlow 15/20 para corpo, 14/20 em 600 para botão, 14/18 em 600 para rótulo e 13/18 para apoio e erros. Números de PC, códigos e atalhos ficam em Space Mono. Ícone comum de 18 e auxiliar de 14. Desenhe um texto com o tamanho indicado e alinhe a caixa pela entrelinha. Os pares verificados atingem 4,5:1 para texto e 3:1 para limites e foco necessários. `borda`, `placa_borda` e `codigo_filete` têm função estrutural ou decorativa. [Fontes](../../identidade/fontes/) · [Ícones e licença](medios/)

| Peça | Padrão | Hover e pressionado |
| --- | --- | --- |
| Janela, barra, painel e cartão | Fundo `fundo`, superfícies `superficie`, texto `texto`, apoio `suave`, linha estrutural `borda` de 1 | A interação pertence aos respectivos controles. |
| Botão secundário | Altura 36, raio 7, recuo horizontal 12, intervalo 8 entre ícone e texto. `campo`, `texto`, borda de 1 em `contorno`. Copiar usa a placa como base. | `secundario_hover` e `secundario_pressionado`. |
| Ícone isolado e item de menu | Alvo mínimo 36 × 36. Fundo transparente sobre a superfície estável. | As duas cores secundárias de interação. |
| Ação principal | Altura 42 na inicial, 38 na compacta e 40 em diálogo e Configurações. `principal` e `principal_texto`, raio 7. | `principal_hover` e `principal_pressionado`. |
| Pasta ativa, seta do cartão e Mais aberto | `selecao` e conteúdo `principal`. Raio 7. | Traço interno em `principal` de 1 no hover e 2 na pressão. |
| Ação de risco | `perigo_fundo`, texto e borda em `erro`. Altura 36 e raio 7. | `perigo_hover` e `perigo_pressionado`. |
| Entrada de texto | `campo`, `texto`, `contorno` de 1 e raio 7. Placeholder em `suave`. Recuo horizontal de 11, ou 8 na compacta. | Hover vazio em `secundario_hover`. Edição em `campo`. Erro com borda e mensagem em `erro`. |
| Marcação e interruptor | Alvo da linha com altura 36. Caixa de 16 × 16 e raio 4, trilha de 36 × 20 e manípulo de 12. Padrão `campo` com `contorno`. Marcado usa `principal` com visto ou manípulo em `principal_texto`. | Use os estados secundários no alvo e os estados principais na trilha marcada. |
| Foco | Anel de 2 em `foco` à distância de 2. Use anel interno no olho, nas linhas de menus e junto ao recorte da janela. | Mantenha o anel quando houver hover ou pressão. |
| Indisponível | Preserve o retângulo com `indisponivel`, `indisponivel_texto` e `contorno`. Retire as ações da sequência de Tab. | Preserve as mesmas cores. Campo somente leitura continua selecionável. |

Use Tab na ordem visual, Enter no formulário ou ação em foco e Esc para fechar camadas. Ofereça nome acessível e dica para todos os botões de ícone. Use IDs estáveis para pasta, PC e ação. Calcule os mesmos retângulos para pintura, clique e foco. Priorize formas, texturas e texto. A placa usa malha arredondada com interpolação entre os dois tons na direção de 125°, com o tom final aos 88% e até a borda. Aproxime a sombra de diálogos com `epaint::Shadow`. Use pontos e linhas nítidos, alinhados pelo DPI onde couber.

## 2. Inicial e muitas conexões

A barra fixa usa altura 49 e recuo horizontal 24, com logo de 79 de largura. Na compacta, use 44, 14 e 71. À direita ficam Configurações e sol no tema escuro ou lua no claro, em alvos de 36 com intervalo 3. A margem inferior tem filete de 1 em `borda`.

Escolha a faixa pela largura cliente e calcule `U = min(largura_disponível − 2 × margem, 1420)`. Centralize a área de trabalho nessa largura disponível, que exclui o trilho quando visível. A barra permanece acima de um único `ScrollArea::vertical()`. Use trilho de 8 em `fundo`, com manípulo em `contorno` e recuo de 2. Preserve filtro e foco por ID ao redimensionar. Em 1280 com 12 cartões, a grade forma três fileiras de quatro. A segunda começa a aparecer na captura e a rolagem alcança o 12º cartão. [ScrollArea em egui 0.37.0](https://docs.rs/egui/0.37.0/egui/containers/scroll_area/struct.ScrollArea.html)

| Largura cliente | Margem lateral | Topo após a barra | Placa e acesso | Grade | Prévia |
| --- | --- | --- | --- | --- | --- |
| 420–760 | 14 | 12 | Placa e formulário em pilha | 2 colunas, intervalo 6 | 4:1 |
| 761–1040 | 24 | 26 | 1,55 para 1, intervalo 24 | 3 colunas, intervalo 12 | 2,6:1 |
| 1041–1499 | 40 | 26 | 1,55 para 1, intervalo 38 | 4 colunas, intervalo 12 | 2,6:1 |
| 1500–1920 | 40 | 36 | 1,55 para 1, intervalo 38 | 4 colunas, intervalo 12 | 2,6:1 |

Em 1280, `U = 1200`, em x40. A placa mede cerca de 706 × 294 em y75 e o campo de acesso tem largura de 456. Em 1920, `U = 1420`, em x250. A placa mede cerca de 840 × 314 em y85. Em 420, `U = 392`, em x14, e os cartões medem 193 de largura.

### Este PC e Acessar outra tela

| Peça | Medidas e comportamento |
| --- | --- |
| Placa Este PC | Altura mínima 294, raio 13 e contorno `placa_borda` de 1. Recuo vertical/horizontal 22/28, ou 22/18 até 1040. A partir de 1500, altura 314 e recuo 26/32. Na compacta, altura por conteúdo e recuo 12/14. |
| Título e selo | Título 23/28, ou 19/24 na compacta. Monitor em `principal` com intervalo 10. Selo à direita em `conectado_fundo` e `conectado`, ponto de 7 e texto 13/17 semibold, raio 5 e recuo 5/9. Compacto 12/16, recuo 3/6. Permita quebra do selo para a linha seguinte se faltar largura. Quando a disponibilidade mudar, troque texto, ícone e papéis semânticos juntos. |
| Número local | “Seu código de acesso” em 14/18, a 32 do topo interno de título e selo, ou 34 no amplo. Compacto 13/17 a 9. Tamanho mono `clamp(44, 0,061 × largura_cliente, 85)` no largo e `clamp(34, 0,10 × largura_cliente, 56)` no compacto. Exemplos de 78, 85 e 42 px em 1280, 1920 e 420. Entrelinha 1,12 em e ajuste de avanço de −0,055 em por caractere. Reserve 0,10 em por lado de cada grupo. Separe grupos por 0,28 em, ou 0,26 em compactos. Cada filete tem 2 de espessura em `codigo_filete` e fica 4 abaixo da caixa de texto, ou 2 na compacta. |
| Ações locais | A linha fica 20 abaixo dos filetes, ou 8 na compacta. Copiar código com largura mínima 134 e altura 36, seguido por estado da senha a 14, ou 9 na compacta. Copie os nove dígitos e mostre “Copiado” com visto, feedback anunciado e a mesma largura. Sem senha fixa, mostre que o pedido requer aceite. |
| Acessar outra tela | Sobre `fundo`, com título e ícone de entrada em `principal`. Título 26/29 ou 21/25; distância da borda superior da placa de 20, ou 24 no amplo. Na pilha, espaço de 11 após a placa. Coloque o formulário a 17 do título, ou 8 na compacta. Rótulos a 4 dos campos. Empilhe os campos no largo com intervalo de 11. Na compacta, ponha lado a lado, pesos 0,9 para 1,1 e intervalo 8. Se a área útil não comportar os dois campos, empilhe. |
| Entradas e envio | Campos 42 ou 38, código 16/22 ou 13/22 e olho de 36 no canto direito a 3 ou 1 da borda superior. Linha de envio a 15 ou 8 dos campos. Checkbox à esquerda e Conectar à direita, largura mínima 129 ou 108 e intervalo de 12. Na compacta, rótulo da marcação em 13/20. Preservar a senha ao alternar visibilidade. Valide nove algarismos e formate em grupos de três durante digitação e colagem. No envio incompleto, marque a borda, escreva “Digite os nove dígitos do outro PC.” a 4 do campo e leve o foco até ele. |

### Pastas e cartões

Comece Conexões salvas 29 após a placa ou 9 após o formulário compacto. Título 26/29 ou 21/25 e Nova pasta à direita. Na compacta, use só o ícone com rótulo acessível. A linha de pastas fica 12 abaixo do cabeçalho e 10 antes dos cartões. No compacto, 2 e 5. Todas, Trabalho, Casa e Sem pasta usam alvos de 36, rótulos em 14/20 (13/20 na compacta), contagem mono de 12 (11 na compacta) e intervalo de 7 (2 na compacta). Pastas adicionais quebram para uma nova linha. “Nova pasta” abre diálogo de até 368, recuo de 18, raio 12, campo a 14 do título e ações a 16 do campo. Ao criar, selecione a nova pasta e mostre “Nenhuma conexão nesta pasta.” quando o filtro estiver vazio.

Cada cartão mede `C = (U − (colunas − 1) × intervalo) / colunas`. Fundo `superficie`, borda `borda` de 1 e raio 10. A prévia ocupa toda a largura interna e tem altura `(C − 2) / proporção`. Arredonde o topo da textura em raio 9. Preencha com recorte de UV, âncora horizontal 50% e vertical 46%, ou 32% nas paisagens da amostra. Use `destaque` a `superficie` como degradê do cartão sem foto, com monitor de 27 numa reserva de 58 × 47 e contorno de 1. Na compacta, monitor de 17 sobre o mesmo fundo.

| Interior do cartão | Normal | Compacta |
| --- | --- | --- |
| Prévia em largura de referência | ~289 × 111 em 1280, ~344 × 132 em 1920 | ~191 × 48 em 420 |
| Identidade | Recuo de 13 desde a borda interna, 8 acima mais intervalo de 3 a partir da prévia. Nome 19/24 e código 13/18 a 2 do nome. | Recuo de 7, linha de identidade com 36 de altura. Nome 15/18 e código 12/16. |
| Linha de ações | 36 de altura, 3 após a identidade, 7 abaixo até a borda interna. Modo 13/16 à esquerda. Seta âmbar e reticências de 36 × 36 à direita, separadas por 2. | 36 de altura, 3 abaixo até a borda interna, modo 12/16, ações sem intervalo. |

Trunque o nome após o limite e mantenha a dica com o nome completo. Apresente modo “Senha salva” ou “Pede aceite” com ícone. Dê foco individual à seta e às reticências. A seta solicita acesso a esse PC. As reticências abrem um menu opaco de até 226, com borda `contorno`, raio 12, recuo 6 e linhas de 36. Alinhe ao canto direito do acionador, 4 abaixo, com opção de abrir acima para caber. Mantenha margem mínima de 8 da área cliente. Use setas para navegar, Enter para confirmar e Esc para devolver foco. A amostra permite copiar o código ou usá-lo no formulário. A implementação pode incluir as ações de edição, mudança de pasta e remoção já oferecidas pelo app.

## 3. Configurações

Barra do app igual à inicial, com engrenagem em `selecao`. Limite a área útil a 1040. Cabeçalho com Voltar 36 × 36 e título 26/29, separados por 12. Na compacta, título 21/25, intervalo de 8 e 12 abaixo do cabeçalho. Use 20 abaixo do cabeçalho no largo. Em 1280, o conteúdo começa em x120. Preferências e Sobre medem aproximadamente 605 e 417, separados por 18. De 420 a 799, empilhe com intervalo de 14. Voltar e Esc devolvem ao ponto de entrada.

Cada painel tem superfície `superficie`, borda `borda` de 1 e raio 12. Cabeçalho de 46 em degradê de placa, recuo horizontal 16, ícone em `principal` e título 16/20 a 8. Linhas de pelo menos 64, recuo 12/16 ou 10/12 até 599. Divisórias em `borda`. Título de linha em 16/20 com apoio 13/18 a 3 do título.

- **Aparência.** Controle em `fundo` de raio 7 com recuo e intervalo de 2. Abas de 36 com ícones, a ativa em `selecao` e `principal`. A preferência vale para toda a janela e os controles da sessão. Permita quebra na compacta.
- **Acesso a este PC.** Campo de nova senha de 40 e largura até 310, com Salvar senha de 40 a 8. O formulário começa 10 após a descrição. Habilite a ação a partir de 12 caracteres válidos. Mantenha feedback do resultado na área de acesso. Mostrar senha atual alterna a exibição na própria linha de senha e remascara ao sair. Remover volta a exigir aceite. Em largura pequena, quebre entre campo e ação.
- **Texto copiado e fechamento.** Interruptor de sincronização, com descrição de que precisa estar ativo nos dois PCs. Preserve o valor confirmado até a resposta da operação. “Sair do silli” aplica a variante de risco, a 9 da descrição sobre fechar a janela.
- **Sobre.** Atualizações têm versão e estado em 13/18 e ação de 36. Atalhos têm duas colunas, separação 10 horizontal e 4 vertical, teclas de raio 4 com códigos em Space Mono 11/18. Segurança usa duas linhas de apoio em 13/18.

## 4. Sessão com Mais aberto

Use a própria barra de sessão, de 58, abaixo da decoração nativa. Recuo horizontal 12, ou 8 até 599. Logo de 79, ou 52 até 599, seguido por nome 15/20 e estado 13/20, ponto de 6 em `conectado`. Trunque o nome quando faltar espaço. Reserve as ações de 36 com intervalo 4. Mais mede 76 e Encerrar sessão 148, ou 36 com ícone até 599. À direita mantenha engrenagem e sol/lua, depois de uma linha `borda` de 1 e recuo de 8.

| Largura | Comandos na barra antes de Mais |
| --- | --- |
| 1121–1920 | Chat, Arquivos, Som, Monitor, Qualidade e Tela cheia |
| 800–1120 | Mesmos comandos, com ícones e dicas. Monitor e Qualidade mantêm a seta. |
| 600–799 | Som, Monitor e Tela cheia. Chat, Arquivos e Qualidade passam a Mais. |
| 420–599 | Comandos concentrados em Mais, seguido de Encerrar, Configurações e tema. |

Mais abre alinhado à direita do seu botão, 6 abaixo, em superfície opaca `superficie`, contorno `contorno` de 1, recuo de 6, raio 12, largura 304 e altura máxima `cliente − 70`. Até 599 ancore em y58 e a 8 da borda direita. Ajuste a rolagem interna à altura disponível. Itens de 36, recuo lateral 8 e intervalo 8. Ícones de comando em `principal`. Separe grupos com filete `borda` e margem 4. Dentro dos grupos, cabeçalho 13/18 e recuo 6/8. Volume tem alvo de 36, trilha de 5 em `campo`/`contorno` e manípulo de 14 em `principal`.

Exiba Capturar mouse e Enviar Ctrl+Alt+Del, Som do outro PC com volume local, Texto copiado, Diagnóstico e Atualizações. Mostre telemetria só ao expandir Diagnóstico. Trate setas, Enter e Esc localmente enquanto o menu tiver foco, preserve as teclas da faixa de volume e devolva foco a Mais ao fechar por teclado. Clique fora fecha o menu. Use a confirmação do ajuste para atualizar seleção, som e qualidade. No aplicativo, o diálogo de Configurações pode manter o vínculo com a sessão em curso no retorno.

Pinte o quadro abaixo da barra em `remoto_barras` (`#000000`). Calcule `escala = min(largura_quadro / largura_textura, altura_quadro / altura_textura)` e centralize o resultado. Pinte a textura com modulação branca opaca e UV de toda a imagem. No exemplo, textura de 1248 × 702 em x16, y58, com duas laterais pretas de 16. Preserve os pixels de origem e o cursor conforme a composição da sessão. O menu ocupa só o seu retângulo e usa contorno interno. A área adjacente fica livre de filtros, véus, molduras e sombras. [Textura de referência](medios/area-remota.png) · [Painter em egui 0.37.0](https://github.com/emilk/egui/blob/0.37.0/crates/egui/src/painter.rs)

## 5. Pedido de acesso e estados

| Cenário | Apresentação | Comportamento |
| --- | --- | --- |
| Pedido de acesso | O anfitrião recebe diálogo central de até 408 com margens mínimas de 20, logo 380 em 420. Fundo `superficie`, borda `contorno`, raio 12, recuo 20 e intervalos 12. Véu `veu` sobre a inicial local. Sombra em `sombra`, deslocamento 12 e desfoque de referência 28. Placa de 44 × 44, raio 12, ícone 22 em `principal` sobre `selecao`. Título 24/30. Identificação em `fundo`, raio 7, recuo 10. Orientação em `aviso_fundo`/`aviso` e prazo em 13/18. Botões de 40 com intervalo 8, Recusar à esquerda de Aceitar acesso. | Traga a janela para frente uma vez por pedido, contenha o foco e comece em Recusar. Esc equivale a recusar. Expire em 30 s no exemplo. Anuncie a decisão ou expiração e restitua foco ao alvo anterior disponível. |
| Senha incorreta | Código de destino preservado. Campo de senha vazio com borda `erro` e texto 13/18 em `erro` abaixo. A ação indica “Tentar de novo”. | Dê foco à senha, descarte o valor da tentativa anterior e limpe a mensagem quando a pessoa editar. |
| Bloqueio | Selo da placa em `perigo_fundo`/`erro`. Faixa de mesma cor após a placa na compacta e em linha inteira sob as duas colunas no largo. Distância de 12, raio 7, recuo 10/14, ícone 18, título 16/20, corpo 14/20 e botão secundário de 36 a 8 do texto. | O cenário mostra cinco tentativas em dez minutos. Use prazos e contagens recebidos do anfitrião. Exponha Desbloquear agora quando permitido. Preserve o acesso de saída a outra tela. |
| Conectando | Código e senha em leitura. Progresso de 36 em `aviso_fundo`/`aviso`, com ícone de 14 e rótulo “Conectando…”. Cancelar de 36 à direita. A fase em 13/18 fica 4 abaixo. | Ações que iniciam outra tentativa ficam indisponíveis. Quando iniciada pela seta, conserve a grade da origem, destaque a borda e mostre “Conectando…” no modo do cartão. Role o mínimo para manter esse cartão visível. Progresso gira em 900 ms ou fica estático com movimento reduzido. Após cancelamento, ignore respostas atrasadas com o ID da tentativa. |
| Sem internet | Faixa em `aviso_fundo`/`aviso` antes da placa, recuo 10/14, raio 7, ícone de 18 e margem inferior 12. Selo “Pronto na rede local” com os mesmos tokens. Na vista de 761 a 1499, use altura mínima de 274 na placa e margem de 25 até os cartões. | Preserve cópia e formulário. Mostre esse estado quando o anfitrião confirmar que a rede local continua disponível. |
| Primeiro uso | Título Conexões salvas seguido a 10 de um painel de altura mínima 212, raio 10 e recuo 20. Placa de 44 × 44 com ícone de monitor de 22. Título 16/20 e texto 15/20, centralizados com intervalo 6 e 4 adicionais antes do título. Ação secundária de 36, com 6 adicionais acima. | “Inserir código” leva ao campo existente e o traz à área visível. Com a primeira conexão salva, passe ao conjunto de pastas e cartões. |

Os protótipos demonstram os fluxos com dados fictícios. A captura de sessão reutiliza a textura da área de trabalho do Brief 3. As paisagens das prévias vêm desse conjunto e da identidade. Os valores dinâmicos do silli são texto no HTML e devem continuar como texto no egui. [Diagnóstico e referências do Brief 3](../DIAGNOSTICO.md) · [Direção escolhida](../direcoes/codigo-1280-escuro.png)

09/12/2026 · **Agente 2 — GPT 6 - Sol do Alcir**
