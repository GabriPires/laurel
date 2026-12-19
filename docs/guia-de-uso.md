# Guia de uso do Laurel

O Laurel guarda os últimos segundos do jogo que você está jogando e salva um clipe quando você aperta uma tecla. Ele acha os seus jogos sozinho, grava o som do jogo separado do microfone e deixa os clipes no seu PC. É gratuito, não tem anúncios e não pede conta.

Este guia vai da instalação ao dia a dia. O que mudou em cada versão fica na [página de versões](https://github.com/GabriPires/laurel/releases).

- [Antes de instalar](#antes-de-instalar)
- [Instalar](#instalar)
- [A primeira abertura](#a-primeira-abertura)
- [Gravar clipes e tirar capturas de tela](#gravar-clipes-e-tirar-capturas-de-tela)
- [A biblioteca](#a-biblioteca)
- [Cortar um clipe](#cortar-um-clipe)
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

## A biblioteca

A biblioteca é a tela inicial, com os clipes e as capturas de tela agrupados por dia.

- **Achar:** o painel da esquerda filtra por tipo, por jogo e por etiqueta. A busca aceita o nome do jogo, do arquivo ou da etiqueta.
- **Ver uma prévia:** deixe o mouse parado sobre um clipe. Ela toca sem som.
- **Abrir:** clique no item. No visualizador, as setas do teclado passam para o anterior e o próximo, **F** põe em tela cheia, **M** silencia e **Esc** volta para a biblioteca.
- **Compartilhar:** no visualizador, **Copiar arquivo** deixa o clipe pronto para colar numa conversa, como no Discord, ou numa pasta. **Mostrar na pasta** abre a pasta com o arquivo.
- **Proteger:** o Laurel usa até 50 GB e, quando passa disso, remove os itens mais antigos. **Manter** protege um item dessa limpeza. O limite muda em **Configurações > Armazenamento**.
- **Excluir:** **Excluir** leva o item para **Excluídos recentemente** (**Excluídos**, no painel da esquerda). Ele espera ali 7 dias antes de ir para a Lixeira do Windows, ou menos, se o limite de espaço acabar antes: os excluídos são os primeiros a sair. Logo depois de excluir, um aviso oferece **Desfazer**. Dentro de **Excluídos**, você pode **Restaurar** ou **Excluir agora**.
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

## Etiquetas

As etiquetas ajudam a achar os clipes e as capturas de tela depois. O Laurel traz 12 etiquetas padrão, como **Clutch**, **Engraçado** e **Vacilo**, e você pode criar as suas.

- **Num item:** no visualizador, clique em **+ Etiqueta** ou aperte **T**. Para criar uma, digite um nome novo.
- **Em vários:** selecione os itens na biblioteca e use **Etiquetas**, na barra que aparece.
- **Para achar:** clique na etiqueta no painel da esquerda ou busque pelo nome dela.
- **Para renomear ou excluir as suas etiquetas:** vá em **Configurações > Etiquetas**.

Uma etiqueta não protege o item do limite de espaço. Para isso, use **Manter**.

## Clipes das conquistas da Steam

Enquanto você joga um jogo da Steam, o Laurel salva um clipe sozinho quando você desbloqueia uma conquista que menos de 10% dos jogadores têm. O clipe sai uns 15 segundos depois, para mostrar o que veio em seguida, e toca um som próprio.

Na biblioteca, esses clipes têm um troféu azul e o filtro **Conquistas**.

Em **Configurações > Clipes automáticos**, você pode:

- incluir todas as conquistas, com **Qualquer conquista**;
- ficar só com as que menos de 5% dos jogadores têm, desligando **Rara** e deixando **Ultra rara**;
- deixar um jogo de fora, na lista **Jogos da Steam**;
- desligar tudo, em **Clipes das conquistas da Steam**.

## As configurações principais

O Laurel já vem pronto para usar. Estas são as opções que mais se mudam:

| Onde | Opção | Como vem | Para que serve |
|---|---|---|---|
| **Gravação** | **Duração do clipe** | 30 segundos | Quanto o clipe guarda de antes do atalho: de 15 segundos a 5 minutos |
| **Gravação** | **Resolução** e **Taxa de quadros** | A do monitor, a 60 fps | Valores menores pesam menos no PC |
| **Gravação** | **Taxa de bits** | 20000 kbps | Menos gera arquivos menores, com menos qualidade de imagem |
| **Gravação** | **Qualidade** | **Equilibrado** | **Desempenho** usa menos a placa de vídeo enquanto você joga |
| **Gravação** | **Som do clipe** | **Jogo e microfone** | Também há **Só o jogo** e **Todo o som do PC e microfone**, que inclui o Discord e a música |
| **Gravação** | **Gravar meu microfone** e **Microfone** | Ligado, com o **Padrão do Windows** | Se a sua voz entra nos clipes e qual microfone usar |
| **Gravação** | **Redução de ruído** | **Desligada** | Tira da sua voz o ruído de ventilador, teclado e ambiente |
| **Jogos** | **Jogos instalados** e **Seus jogos** | Todos os jogos que o Laurel achou | Parar de gravar um jogo ou adicionar um que ele não achou |
| **Armazenamento** | **Pasta de captura** | **Laurel**, dentro de **Vídeos** | Onde ficam os clipes e as capturas de tela |
| **Armazenamento** | **Manter a pasta abaixo de um tamanho** | 50 GB | Quanto espaço o Laurel pode usar |
| **Notificações** | **Mostrar avisos sobre os jogos** | Desligado | Um aviso curto sobre o jogo quando um clipe é salvo. Alguns jogos podem ter uma leve instabilidade enquanto ele aparece |

A busca, no topo das configurações, acha uma opção pelo nome.

## Atualizações e versões de teste

Pouco depois de abrir, o Laurel verifica se existe uma versão nova. Se existir, aparece um aviso na janela: **O que mudou** abre a página daquela versão, e **Instalar e reiniciar** faz a atualização. Nada é instalado sem você clicar. Suas configurações, seus clipes e suas etiquetas continuam iguais.

Em **Configurações > Sobre**, **Verificar agora** faz a consulta na hora, e **Verificar atualizações** desliga a consulta automática.

**Versões de teste:** elas saem antes de chegar a todos e podem ter erros. Para recebê-las, ligue **Configurações > Sobre > Receber versões de teste**. Se você desligar depois, o Laurel não volta para uma versão anterior: você fica com a que tem até uma versão estável passar dela.

## Problemas comuns

**O Laurel não abre, ou o Windows diz que o bloqueou.** Pode ser o Controle Inteligente de Aplicativos, que fica no app **Segurança do Windows**. Veja [Antes de instalar](#antes-de-instalar).

**O jogo não é gravado.** Abra o jogo e vá em **Configurações > Jogos**. Em **Seus jogos**, escolha o programa na lista dos que estão abertos e clique em **Adicionar**, ou use **Procurar…** para achar o arquivo `.exe` dele. Confira também se **Gravar jogos** está ligado, no topo da janela.

**O jogo roda como administrador.** O Laurel só consegue gravá-lo se também rodar assim. Abra a janela do Laurel e clique em **Reiniciar como administrador**.

**O clipe saiu sem a minha voz.** Se aparecer o aviso **O Windows está bloqueando o microfone**, clique em **Abrir configurações de privacidade**, permita que os aplicativos da área de trabalho usem o microfone e clique em **Tentar de novo**. Sem o aviso, confira **Gravar meu microfone** e **Microfone** em **Configurações > Gravação**.

**O Discord ou a música não saem no clipe.** O Laurel grava só o jogo e a sua voz. Para incluir o resto, escolha **Todo o som do PC e microfone** em **Configurações > Gravação > Som do clipe**.

**O fone Bluetooth fica com o som pior durante o jogo.** Isso acontece quando o Laurel grava com o microfone do fone. Escolha outro microfone ou desligue **Gravar meu microfone**.

**Aparece uma borda amarela em volta do jogo.** No Windows 10, ela aparece quando o Laurel precisa gravar pela janela do jogo. Em geral ela some sozinha, quando ele consegue voltar à captura normal. Em alguns jogos, como o Roblox, ela fica o tempo todo.

**O jogo ficou mais pesado.** Em **Configurações > Gravação**, troque a **Qualidade** para **Desempenho** ou diminua a **Resolução** e a **Taxa de quadros**. Em **Configurações > Notificações**, deixe **Mostrar avisos sobre os jogos** desligado.

**A gravação pausou.** O Laurel pausa quando sobram menos de 2 GB no disco dos clipes e volta sozinho quando você libera espaço, com cerca de 3 GB livres.

**O Laurel parou de gravar.** Quando o motor de gravação falha, o Laurel tenta religá-lo sozinho. Se o topo da janela mostrar **Falha no motor**, vá em **Configurações > Avançado** e clique em **Reiniciar o motor**. Se a gravação não voltar, escolha **Sair** no menu da bandeja e abra o Laurel de novo.

**Um clipe antigo sumiu.** Ele pode ter saído pelo limite de espaço. Procure na Lixeira do Windows, para onde esses arquivos vão por padrão. Para não acontecer de novo, use **Manter** nos clipes importantes ou aumente o limite em **Configurações > Armazenamento**.

### Como relatar um problema

Preencha o [formulário de problema](https://github.com/GabriPires/laurel/issues/new?template=1-problem.yml), no GitHub. É preciso ter uma conta lá, que é gratuita. O formulário pergunta:

- o que aconteceu e o que você esperava;
- qual era o jogo;
- a sua placa de vídeo, a versão do Windows e a do Laurel, que aparece em **Configurações > Sobre**.

Os logs ajudam a achar a causa, mas são opcionais. **Configurações > Avançado > Salvar logs para enviar** cria um arquivo `.zip` na pasta **Downloads**. **Tudo o que você põe numa issue é público**, e os logs mostram, entre outras coisas, os jogos que você jogou, alguns programas e pastas, as peças do seu PC e as suas configurações. O nome do seu usuário do Windows fica escondido na maioria dos casos. Antes de enviar, veja [o que os logs mostram](../PRIVACY.md#o-que-os-logs-mostram).

Para uma ideia, há o [formulário de ideia](https://github.com/GabriPires/laurel/issues/new?template=2-idea.yml). Uma falha de segurança não vai numa issue: veja a [página de segurança](../SECURITY.md#segurança).

## Privacidade

Seus clipes, sua voz e suas configurações ficam no seu PC. O Laurel não tem conta, anúncios nem telemetria própria.

Algumas consultas vão para a internet enquanto ele roda:

- **ao GitHub,** para saber se existe uma versão nova;
- **à Valve,** para saber a raridade das conquistas do jogo da Steam que você está jogando;
- **à Microsoft,** feitas pelo WebView2, a parte do Windows que desenha a janela do Laurel.

As duas primeiras podem ser desligadas no Laurel; a terceira, não. A [página de privacidade](../PRIVACY.md#privacidade) diz o que vai em cada uma e como desligá-las. Você também chega a ela por **Configurações > Sobre > Abrir página de privacidade**.

## Desinstalar

1. Se não quiser guardar os clipes que já excluiu, abra **Excluídos**, no painel da esquerda da biblioteca, e clique em **Esvaziar**. Eles vão para a Lixeira do Windows.
2. Nas Configurações do Windows, abra **Aplicativos > Aplicativos instalados** (no Windows 10, **Aplicativos e recursos**), procure **Laurel** e desinstale.
3. O desinstalador tem a caixa **Remover dados do programa**. Marque-a só se quiser apagar também as configurações, os logs e o índice da biblioteca, que guarda as etiquetas e as marcas **Manter**.

Os clipes e as capturas de tela nunca são apagados: eles ficam na pasta de captura, inclusive os que ainda estavam em **Excluídos recentemente**, numa pasta oculta chamada `.deleted`. O Microsoft Visual C++ Runtime e o WebView2 também ficam, porque outros programas os usam.
