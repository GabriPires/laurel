# Guia de uso do Laurel

O Laurel guarda os últimos segundos do jogo que você está jogando e salva um clipe quando você aperta uma tecla. Ele acha os seus jogos sozinho, grava o som do jogo separado do microfone e deixa os clipes no seu PC. É gratuito, não tem anúncios e não pede conta.

Se preferir, ele também grava o jogo do começo ao fim. Este guia vai da instalação ao dia a dia. O que mudou em cada versão fica na [página de versões](https://github.com/GabriPires/laurel/releases).

- [Antes de instalar](#antes-de-instalar)
- [Instalar](#instalar)
- [A primeira abertura](#a-primeira-abertura)
- [Gravar clipes e tirar capturas de tela](#gravar-clipes-e-tirar-capturas-de-tela)
- [Gravar a sessão inteira](#gravar-a-sessão-inteira)
- [A biblioteca](#a-biblioteca)
- [Cortar um clipe](#cortar-um-clipe)
- [Rever e cortar uma sessão](#rever-e-cortar-uma-sessão)
- [Etiquetas](#etiquetas)
- [Clipes das conquistas da Steam](#clipes-das-conquistas-da-steam)
- [As configurações principais](#as-configurações-principais)
- [Atualizações e versões de teste](#atualizações-e-versões-de-teste)
- [Problemas comuns](#problemas-comuns)
- [Privacidade](#privacidade)
- [Desinstalar](#desinstalar)

## Antes de instalar

- **Windows:** Windows 10 (versão 2004 ou mais nova) ou Windows 11, de 64 bits.
- **Placa de vídeo:** o Laurel foi feito para placas NVIDIA, AMD e Intel, e usa o processador quando não há nenhuma. Até agora, ele só foi testado em placas NVIDIA. Se a sua é AMD ou Intel, [conte como foi](https://github.com/GabriPires/laurel/issues/new?template=3-amd-intel.yml), mesmo que tudo tenha dado certo.
- **Outros gravadores:** não precisa desinstalar o OBS nem outro gravador de clipes.
- **O instalador não é assinado.** Por isso, o Windows mostra um aviso antes de abri-lo. O passo a passo está em [Instalar](#instalar).
- **O Controle Inteligente de Aplicativos pode impedir o Laurel de abrir.** Essa proteção do Windows 11, quando está ligada, bloqueia programas sem assinatura que ela não conhece, e não dá para liberar um programa só. Se ela bloquear o Laurel, ele não vai funcionar nesse PC por enquanto. Não desligue a proteção por causa dele.

## Instalar

1. Abra a página da [versão mais recente](https://github.com/GabriPires/laurel/releases/latest), que é sempre a estável mais nova. Na [página de versões](https://github.com/GabriPires/laurel/releases), as que têm a marca **Pre-release** são de teste: veja [Atualizações e versões de teste](#atualizações-e-versões-de-teste).
2. Na página da versão mais recente, na parte **Assets**, baixe o arquivo que termina em `_x64-setup.exe`.
3. Abra o arquivo. Se aparecer o aviso **O Windows protegeu o computador**, clique em **Mais informações** e depois em **Executar assim mesmo**. O aviso aparece porque o instalador não é assinado.
4. Siga o instalador. Ele instala o Laurel só para o seu usuário, sem pedir administrador. A exceção é quando falta no PC o Microsoft Visual C++ Runtime, de que o Laurel precisa para gravar: aí o Windows pede permissão para instalá-lo. Se faltar o WebView2, que o Windows 11 já traz, o instalador o baixa da Microsoft.
5. No fim, abra o Laurel pelo próprio instalador ou, mais tarde, pelo menu Iniciar.

**Para conferir o arquivo antes de abrir (opcional):** a página da versão mostra o SHA-256 do instalador. No PowerShell, rode o comando abaixo na pasta em que você o baixou e compare o resultado:

```powershell
Get-FileHash .\Laurel_*_x64-setup.exe
```

## A primeira abertura

O Laurel abre em português ou em inglês, conforme o idioma do Windows. Para trocar, vá em **Configurações > Idioma**. As configurações abrem pelo ícone no canto de baixo, à esquerda.

Na primeira vez, aparece o aviso **O Laurel inicia com o Windows**. Com **Manter ligado**, ele abre com o PC e espera na bandeja, ao lado do relógio, pronto para gravar. Com **Desligar**, você o abre quando quiser. Dá para mudar depois em **Configurações > Inicialização**.

Fechar a janela não fecha o Laurel: ele continua na bandeja. Clique no ícone para abrir a janela de novo. Para fechar de vez, clique no ícone com o botão direito e escolha **Sair**.

## Gravar clipes e tirar capturas de tela

1. **Abra um jogo.** O Laurel acha os jogos da Steam, da Epic, da Riot e da Xbox, e alguns de fora dessas lojas, como o Minecraft. No topo da janela, **Esperando um jogo** muda para **Gravando** com o nome do jogo.
2. **Aperte F8** para salvar um clipe com os últimos 30 segundos. Se o jogo acabou de abrir, o clipe tem só o que já foi gravado.
3. **Aperte Shift+F8** para tirar uma captura de tela.

Um som confirma que deu certo. Os arquivos vão para a pasta **Laurel**, dentro da sua pasta **Vídeos** (os clipes em **Clips**, as capturas de tela em **Screenshots**), e aparecem na biblioteca. Os botões **Salvar clipe** e **Captura de tela**, no topo da janela, e o menu da bandeja fazem o mesmo que os atalhos.

**Trocar os atalhos:** em **Configurações > Atalhos**, clique em **Alterar** e aperte a tecla nova. Serve uma tecla F, uma tecla com Ctrl ou Alt, ou o botão do meio ou um botão lateral do mouse. O jogo também recebe a tecla, então escolha uma que ele não use.

**Parar de gravar por um tempo:** desligue **Gravar jogos**, no topo da janela.

**Gravar a tela fora dos jogos:** por padrão, o Laurel só grava jogos. Para guardar também os últimos segundos da tela, ligue **Configurações > Gravação > Gravar a tela quando nenhum jogo estiver aberto**. Esses clipes só têm o som do PC se o **Som do clipe**, na mesma página, for **Todo o som do PC e microfone**.

## Gravar a sessão inteira

*A partir da versão 1.1.0.*

Em vez de guardar só os últimos segundos, o Laurel pode gravar cada jogo do começo ao fim, num arquivo só. Você joga, marca os momentos bons com o **F8** e tira os clipes depois.

**Ligar:** em **Configurações > Gravação > O que gravar**, troque **Só clipes** por **Sessão inteira**. Vale para todos os jogos, e a gravação começa sozinha quando um jogo abre. A troca vale na hora, também no meio de um jogo. A gravação da tela fora dos jogos continua só com clipes, e ali o **F8** salva um clipe como antes.

**Espaço:** com as configurações de vídeo que já vêm no Laurel, são cerca de 8,4 GB por hora. O texto embaixo de **O que gravar** mostra o número para as suas. As sessões têm um [limite de espaço só delas](#o-espaço-das-sessões).

**Marcar um momento:** durante uma sessão, o **F8** não salva um clipe: ele põe um marcador naquele ponto do vídeo, e um som próprio confirma. No topo da janela, o botão **Salvar clipe** passa a ser **Adicionar marcador**. As conquistas da Steam que virariam um clipe também viram marcadores, com um troféu azul.

**Quando o jogo fecha,** a sessão vai para a pasta **Sessions**, ao lado de **Clips**, e aparece na biblioteca. Uma sessão com menos de 1 minuto e sem marcador é descartada.

O que mais acaba com uma sessão, e deixa guardado o que já foi gravado:

- **Ir para outro jogo** por mais de uns 30 segundos (ou só alguns, se o Laurel ainda não tiver conseguido a captura normal do primeiro): a sessão do primeiro termina, e a do segundo começa. Se você voltar, o primeiro ganha outro arquivo. Minimizar o jogo não termina a sessão.
- **O PC dormir com o jogo aberto:** a sessão termina ali, sem o tempo em que ele dormiu. Ao acordar, começa outra, em outro arquivo.
- **Desligar Gravar jogos,** mudar as configurações de vídeo ou voltar para **Só clipes**.
- **O disco quase cheio,** com menos de 2 GB livres.
- **Um erro na gravação:** um aviso aparece sobre o jogo. Conforme o erro, o Laurel começa outra sessão ou guarda só clipes até o jogo fechar.

**Se o PC ou o Laurel fechar no meio de uma sessão,** ela não se perde. O Laurel a recupera sozinho, com os marcadores, quando estiver aberto e sem nenhum jogo rodando. Para isso, o disco precisa de espaço para uma cópia dela por um momento.

### O espaço das sessões

As sessões podem usar até 50 GB, fora os 50 GB dos clipes e das capturas de tela, e uma sessão nunca faz sair um clipe. Quando passam disso, as mais antigas saem, também enquanto uma nova é gravada. **Manter** protege uma sessão dessa limpeza, e a mais recente fica até outra terminar. O limite muda em **Configurações > Armazenamento > Limite de tamanho das sessões**.

**As sessões não vão para a Lixeira do Windows,** onde continuariam ocupando o disco. As que o limite remove são apagadas de vez.

## A biblioteca

A biblioteca é a tela inicial, com os clipes, as sessões e as capturas de tela agrupados por dia.

- **Achar:** o painel da esquerda filtra por tipo, por jogo e por etiqueta. A busca aceita o nome do jogo, do arquivo ou da etiqueta.
- **Ver uma prévia:** deixe o mouse parado sobre um clipe. Ela toca sem som.
- **Abrir:** clique no item. No visualizador, as setas do teclado passam para o anterior e o próximo, **F** põe em tela cheia, **M** silencia e **Esc** volta para a biblioteca.
- **Compartilhar:** no visualizador, **Copiar arquivo** deixa o clipe pronto para colar numa conversa, como no Discord, ou numa pasta. **Mostrar na pasta** abre a pasta com o arquivo.
- **Proteger:** os clipes e as capturas de tela usam até 50 GB e, quando passam disso, os mais antigos saem. **Manter** protege um item dessa limpeza. O limite muda em **Configurações > Armazenamento**, e o das sessões é [outro](#o-espaço-das-sessões).
- **Excluir:** **Excluir** leva o item para **Excluídos recentemente** (**Excluídos**, no painel da esquerda). Ele espera ali 7 dias antes de ir para a Lixeira do Windows, ou menos, se o limite de espaço acabar antes: os excluídos são os primeiros a sair. Logo depois de excluir, um aviso oferece **Desfazer**. Dentro de **Excluídos**, você pode **Restaurar** ou **Excluir agora**. Uma sessão espera ali do mesmo jeito, mas depois é apagada de vez, sem passar pela Lixeira.
- **Escolher vários de uma vez:** use **Ctrl+clique**, o clique direito ou a caixa no canto do item. **Shift+clique** pega um intervalo, e **Ctrl+A** pega tudo. A barra que aparece tem **Manter**, **Etiquetas** e **Excluir**.

## Cortar um clipe

1. Abra o clipe. A linha do tempo fica embaixo do vídeo.
2. Arraste as duas alças até o trecho que você quer. Ou pare o vídeo no ponto certo e use **Começar aqui** (tecla **I**) e **Terminar aqui** (tecla **O**).
3. Confira com **Reproduzir a seleção** (**Espaço**).
4. Escolha o modo:
   - **Rápido:** salva em cerca de um segundo, mas pode começar um pouco antes do ponto que você escolheu. Uma linha amarela mostra onde ele começa.
   - **Exato:** começa exatamente no ponto escolhido, mas demora mais.
5. Salve:
   - **Salvar cópia cortada** cria um clipe novo e mantém o original.
   - **Salvar e excluir o original** põe o trecho no lugar do clipe e leva o original para **Excluídos recentemente**. **Desfazer**, no aviso que aparece, traz o original de volta, ao lado do clipe cortado.

## Rever e cortar uma sessão

*A partir da versão 1.1.0.*

As sessões ficam na biblioteca, no filtro **Sessões**. No cartão, uma faixa embaixo da imagem mostra onde estão os marcadores.

1. Abra a sessão. Embaixo do vídeo há duas barras: a de cima mostra alguns minutos, e a de baixo, a sessão inteira. Clique em qualquer uma para ir àquele ponto.
2. Clique num marcador, na lista da direita ou nas barras. O Laurel seleciona os segundos antes dele, na **Duração do clipe** das configurações, e repete o trecho. Numa conquista, são os 15 segundos antes e os 15 depois.
3. Se precisar, ajuste o trecho: arraste as alças ou use **‹** e **›**, ao lado de **Início** e **Fim**, que andam um quadro por vez (com **Shift**, 1 segundo). Para escolher um trecho sem marcador, vá até ele e use **Início** (tecla **I**) e **Fim** (tecla **O**).
4. Clique em **Salvar cópia cortada**. O trecho vira um clipe comum, e a sessão continua inteira.

- **Ver mais ou menos minutos na barra de cima:** use os botões de 2, 5, 10 e 30 minutos ou a roda do mouse.
- **Pôr um marcador depois:** pare no ponto e clique em **+ Marcador em…**, no topo da lista, ou aperte **B**.
- **Tirar um marcador:** clique no **×** dele, na lista.

## Etiquetas

As etiquetas ajudam a achar os clipes e as capturas de tela depois. O Laurel traz 12 etiquetas padrão, como **Clutch**, **Engraçado** e **Vacilo**, e você pode criar as suas.

- **Num item:** no visualizador, clique em **+ Etiqueta** ou aperte **T**. Para criar uma, digite um nome novo.
- **Em vários:** selecione os itens na biblioteca e use **Etiquetas**, na barra que aparece.
- **Para achar:** clique na etiqueta no painel da esquerda ou busque pelo nome dela.
- **Para renomear ou excluir as suas etiquetas:** vá em **Configurações > Etiquetas**.

Uma etiqueta não protege o item do limite de espaço. Para isso, use **Manter**.

## Clipes das conquistas da Steam

Enquanto você joga um jogo da Steam, o Laurel salva um clipe sozinho quando você desbloqueia uma conquista que menos de 10% dos jogadores têm. O clipe sai uns 15 segundos depois, para mostrar o que veio em seguida, e toca um som próprio.

Na biblioteca, esses clipes têm um troféu azul e o filtro **Conquistas**. Quando o Laurel está gravando a [sessão inteira](#gravar-a-sessão-inteira), a conquista vira um marcador nela, em vez de um clipe.

Em **Configurações > Clipes automáticos**, você pode:

- incluir todas as conquistas, com **Qualquer conquista**;
- ficar só com as que menos de 5% dos jogadores têm, desligando **Rara** e deixando **Ultra rara**;
- deixar um jogo de fora, na lista **Jogos da Steam**;
- desligar tudo, em **Clipes das conquistas da Steam**.

## As configurações principais

O Laurel já vem pronto para usar. Estas são as opções que mais se mudam:

| Onde | Opção | Como vem | Para que serve |
|---|---|---|---|
| **Gravação** | **O que gravar** | **Só clipes** | Com **Sessão inteira**, cada jogo é gravado do começo ao fim (a partir da versão 1.1.0) |
| **Gravação** | **Duração do clipe** | 30 segundos | Quanto o clipe guarda de antes do atalho: de 15 segundos a 5 minutos |
| **Gravação** | **Resolução** e **Taxa de quadros** | A do monitor, a 60 fps | Valores menores pesam menos no PC |
| **Gravação** | **Taxa de bits** | 20000 kbps | Menos gera arquivos menores, com menos qualidade de imagem |
| **Gravação** | **Qualidade** | **Equilibrado** | **Desempenho** usa menos a placa de vídeo enquanto você joga |
| **Gravação** | **Som do clipe** | **Jogo e microfone** | Também há **Só o jogo** e **Todo o som do PC e microfone**, que inclui o Discord e a música |
| **Gravação** | **Gravar meu microfone** e **Microfone** | Ligado, com o **Padrão do Windows** | Se a sua voz entra nos clipes e qual microfone usar |
| **Gravação** | **Redução de ruído** | **Desligada** | Tira da sua voz o ruído de ventilador, teclado e ambiente |
| **Jogos** | **Jogos instalados** e **Seus jogos** | Todos os jogos que o Laurel achou | Parar de gravar um jogo ou adicionar um que ele não achou |
| **Armazenamento** | **Pasta de captura** | **Laurel**, dentro de **Vídeos** | Onde ficam os clipes, as sessões e as capturas de tela |
| **Armazenamento** | **Limite de tamanho dos clipes e capturas de tela** | 50 GB | Quanto espaço os clipes e as capturas de tela podem usar |
| **Armazenamento** | **Limite de tamanho das sessões** | 50 GB | Quanto espaço as sessões inteiras podem usar (a partir da versão 1.1.0) |
| **Notificações** | **Mostrar avisos sobre os jogos** | Desligado | Um aviso curto sobre o jogo quando um clipe é salvo. Alguns jogos podem ter uma leve instabilidade enquanto ele aparece |
| **Aparência** | **Animações** | Ligado | Transições suaves nas telas do Laurel. Se as animações estiverem desligadas no Windows, o Laurel também não as usa |

A busca, no topo das configurações, acha uma opção pelo nome.

## Atualizações e versões de teste

Pouco depois de abrir, o Laurel verifica se existe uma versão nova. Se existir, aparece um aviso na janela: **O que mudou** abre a página daquela versão, e **Instalar e reiniciar** faz a atualização. Nada é instalado sem você clicar. Suas configurações, seus clipes e suas etiquetas continuam iguais.

Em **Configurações > Sobre**, **Verificar agora** faz a consulta na hora, e **Verificar atualizações** desliga a consulta automática.

**Versões de teste:** elas saem antes de chegar a todos e podem ter erros. Para recebê-las, ligue **Configurações > Sobre > Receber versões de teste**. Se você desligar depois, o Laurel não volta para uma versão anterior: você fica com a que tem até uma versão estável passar dela.

## Problemas comuns

**O Laurel não abre, ou o Windows diz que o bloqueou.** Pode ser o Controle Inteligente de Aplicativos, que fica no app **Segurança do Windows**. Veja [Antes de instalar](#antes-de-instalar).

**O jogo não é gravado.** Abra o jogo e vá em **Configurações > Jogos**. Em **Seus jogos**, escolha o programa na lista dos que estão abertos e clique em **Adicionar**, ou use **Procurar…** para achar o arquivo `.exe` dele. Confira também se **Gravar jogos** está ligado, no topo da janela.

**O jogo roda como administrador.** O Laurel só consegue gravá-lo se também rodar assim. Abra a janela do Laurel e clique em **Reiniciar como administrador**.

**O F8 não salvou um clipe.** Se **O que gravar** estiver em **Sessão inteira**, durante um jogo ele põe um marcador na sessão. Quando o jogo fechar, abra a sessão e [corte o clipe dela](#rever-e-cortar-uma-sessão). Para voltar a salvar clipes na hora, escolha **Só clipes** em **Configurações > Gravação**.

**O clipe saiu sem a minha voz.** Se aparecer o aviso **O Windows está bloqueando o microfone**, clique em **Abrir configurações de privacidade**, permita que os aplicativos da área de trabalho usem o microfone e clique em **Tentar de novo**. Sem o aviso, confira **Gravar meu microfone** e **Microfone** em **Configurações > Gravação**.

**O Discord ou a música não saem no clipe.** O Laurel grava só o jogo e a sua voz. Para incluir o resto, escolha **Todo o som do PC e microfone** em **Configurações > Gravação > Som do clipe**.

**O fone Bluetooth fica com o som pior durante o jogo.** Isso acontece quando o Laurel grava com o microfone do fone. Escolha outro microfone ou desligue **Gravar meu microfone**.

**Aparece uma borda amarela em volta do jogo.** No Windows 10, ela aparece quando o Laurel precisa gravar pela janela do jogo. Em geral ela some sozinha, quando ele consegue voltar à captura normal. Em alguns jogos, como o Roblox, ela fica o tempo todo.

**O jogo ficou mais pesado.** Em **Configurações > Gravação**, troque a **Qualidade** para **Desempenho** ou diminua a **Resolução** e a **Taxa de quadros**. Em **Configurações > Notificações**, deixe **Mostrar avisos sobre os jogos** desligado.

**A gravação pausou.** O Laurel pausa quando sobram menos de 2 GB no disco dos clipes e volta sozinho quando você libera espaço, com cerca de 3 GB livres.

**O Laurel parou de gravar.** Quando o motor de gravação falha, o Laurel tenta religá-lo sozinho. Se o topo da janela mostrar **Falha no motor**, vá em **Configurações > Avançado** e clique em **Reiniciar o motor**. Se a gravação não voltar, escolha **Sair** no menu da bandeja e abra o Laurel de novo.

**Um clipe antigo sumiu.** Ele pode ter saído pelo limite de espaço. Procure na Lixeira do Windows, para onde esses arquivos vão por padrão. Para não acontecer de novo, use **Manter** nos clipes importantes ou aumente o limite em **Configurações > Armazenamento**. Uma sessão que saiu pelo limite não está na Lixeira e não tem como voltar.

### Como relatar um problema

Preencha o [formulário de problema](https://github.com/GabriPires/laurel/issues/new?template=1-problem.yml), no GitHub. É preciso ter uma conta lá, que é gratuita. O formulário pergunta:

- o que aconteceu e o que você esperava;
- qual era o jogo;
- a sua placa de vídeo, a versão do Windows e a do Laurel, que aparece em **Configurações > Sobre**.

Os logs ajudam a achar a causa, mas são opcionais. **Configurações > Avançado > Salvar logs para enviar** cria um arquivo `.zip` na pasta **Downloads**. **Tudo o que você põe numa issue é público**, e os logs mostram, entre outras coisas, os jogos que você jogou, alguns programas e pastas, as peças do seu PC e as suas configurações. O nome do seu usuário do Windows fica escondido na maioria dos casos. Antes de enviar, veja [o que os logs mostram](../PRIVACY.md#o-que-os-logs-mostram).

Para uma ideia, há o [formulário de ideia](https://github.com/GabriPires/laurel/issues/new?template=2-idea.yml). Uma falha de segurança não vai numa issue: veja a [página de segurança](../SECURITY.md#segurança).

## Privacidade

Seus clipes, suas sessões, sua voz e suas configurações ficam no seu PC. O Laurel não tem conta, anúncios nem telemetria própria.

Algumas consultas vão para a internet enquanto ele roda:

- **ao GitHub,** para saber se existe uma versão nova. Nessa hora, o Windows também pode perguntar às empresas que emitiram os certificados do GitHub se eles ainda valem;
- **à Valve,** para saber a raridade das conquistas do jogo da Steam que você está jogando;
- **à Microsoft,** feitas pelo WebView2, a parte do Windows que desenha a janela do Laurel.

As duas primeiras podem ser desligadas no Laurel; a terceira, não. A [página de privacidade](../PRIVACY.md#privacidade) diz o que vai em cada uma e como desligá-las. Você também chega a ela por **Configurações > Sobre > Abrir página de privacidade**.

## Desinstalar

1. Se não quiser guardar o que já excluiu, abra **Excluídos**, no painel da esquerda da biblioteca, e clique em **Esvaziar**. Os clipes e as capturas de tela vão para a Lixeira do Windows, e as sessões são apagadas de vez.
2. Nas Configurações do Windows, abra **Aplicativos > Aplicativos instalados** (no Windows 10, **Aplicativos e recursos**), procure **Laurel** e desinstale.
3. O desinstalador tem a caixa **Remover dados do programa**. Marque-a só se quiser apagar também as configurações, os logs e o índice da biblioteca, que guarda as etiquetas, os marcadores das sessões e as marcas **Manter**.

Os clipes, as sessões e as capturas de tela nunca são apagados: eles ficam na pasta de captura, inclusive os que ainda estavam em **Excluídos recentemente**, numa pasta oculta chamada `.deleted`. O Microsoft Visual C++ Runtime e o WebView2 também ficam, porque outros programas os usam.
