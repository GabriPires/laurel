# Privacy

*[Em português](#privacidade)*

Laurel has no account, no ads and no telemetry of its own. Your clips, your recorded games, your voice and your settings stay on your PC. A few requests do go to the internet while Laurel runs, and this page lists all of them.

Whoever receives a request sees your network address (IP), as on any access to the internet. To find each address, your PC asks the DNS service set in Windows, as any program does.

## What goes to the internet

### A new version: GitHub

- **When:** about 15 seconds after Laurel opens, when you click **Check now**, and when you turn **Get test versions** on or off.
- **Who receives it:** GitHub, where Laurel is published (`github.com` and `release-assets.githubusercontent.com`).
- **What it sends:** the request for a small public file that says which version is the newest, and a second one if you get test versions. It carries the name of the updater Laurel uses, `tauri-plugin-updater`, and its version. It does not say which Laurel you have, and nothing in it is about you, your PC or your clips.
- **If you click Install and restart:** Laurel downloads the installer of the new version from the same place. It never does that by itself.
- **The certificate check:** before it trusts GitHub's answer, Laurel has Windows check that GitHub's certificates are still valid. When Windows does not have a recent answer, it asks the companies that issued them: today, Sectigo (`ocsp.sectigo.com`) and, for GitHub's file server, Let's Encrypt (`lencr.org`). What we read of the request to Sectigo has only which certificate it is about. The one to Let's Encrypt downloads its list of certificates that are no longer valid; we did not see it happen, because Windows already had the list.
- **How to turn it off:** **Settings > About > Check for updates**, which also stops the certificate check. After that, Laurel only asks when you click **Check now**.

### How rare an achievement is: Valve

- **When:** when Laurel starts to record a Steam game and the clips of Steam achievements are on, as they are from the start. Laurel keeps the answer and does not ask about that game again for a week.
- **Who receives it:** Valve, the owner of Steam (`api.steampowered.com`).
- **What it sends:** the number of the game on Steam, to get the share of players who have each achievement, and the name `Laurel`. Not your Steam account, and not your achievements.
- **How to turn it off:** **Settings > Auto-clip > Clip Steam achievements**. To leave out one game only, turn it off in the list on the same page.

Laurel learns which achievements you unlock from the Steam app that is already open on your PC. For that, it connects to Steam as part of the game you are playing. What the Steam app sends to Valve is up to Steam, and we did not check it.

### Laurel's window: Microsoft

Laurel's window is drawn by **Microsoft Edge WebView2**, a part of Windows that many programs use. WebView2 makes requests of its own to Microsoft. Laurel does not ask for them and does not use the answers.

- **When:** when Laurel opens, about a minute later, and from time to time while it is open.
- **Who receives it:** Microsoft (`config.edge.skype.com` for WebView2's settings, and `edge.microsoft.com` and `msedge.b.tlu.dl.delivery.mp.microsoft.com` for updates of its parts, such as lists of revoked certificates).
- **What it sends:** the versions of WebView2, of its parts and of Windows, the type of processor, the amount of memory, your language, when Laurel first used WebView2, and a random number that identifies Laurel's WebView2 on your PC. We found nothing from Laurel in the requests we could read: no clip, no game, no file name.
- **What we could not read:** WebView2 also connects to a Microsoft server with a certificate of `outlook.com`. That connection is encrypted and WebView2 does not list it in its own log, so we do not know what it carries.
- **Diagnostic data:** Microsoft says WebView2 also sends diagnostic data, according to the **Diagnostic data** setting of Windows, and a report if it crashes. See [Data and privacy in WebView2](https://learn.microsoft.com/microsoft-edge/webview2/concepts/data-privacy).
- **How to turn it off:** Laurel has no option for this. In Windows, **Settings > Privacy & security > Diagnostics & feedback** limits the diagnostic data.

### Only when you ask, or when you install

- **Open on GitHub**, **What's new** and **Open privacy page** open a page in your browser.
- The installer carries what Laurel needs. If your PC does not have WebView2, which Windows 11 already brings, Microsoft's own installer downloads it from Microsoft.

## What stays on your PC

- **Clips, screenshots and whole sessions,** in the capture folder you chose. Laurel never sends them. They leave your PC only if you share them.
- **What you deleted,** in **Recently deleted**, for the number of days you chose. It waits in a hidden folder called `.deleted`, inside the capture folder.
- **Laurel's own data,** in `%LOCALAPPDATA%\dev.laurel.app`: your settings, the list of your clips and sessions with their tags and markers, the thumbnails and the small pictures of the timeline, the percentages of the achievements, the logs, and the files of WebView2.

If you uninstall Laurel, the clips, screenshots and sessions stay, and so do the ones still in `.deleted`: empty **Recently deleted** first if you do not want them. Laurel's own data goes only if you tick the box that deletes it.

## What the logs show

Laurel writes down what it does, to help find a problem. The logs stay on your PC, and nobody receives them unless you send them. **Settings > Advanced > Save logs to send** puts them in one `.zip` in your Downloads folder, and you choose whether to send it.

**What the .zip has:**

- what Laurel and its recording engine did, with the time of each line: the last five times Laurel was open, and sometimes older ones;
- the versions of Laurel and Windows;
- your hardware: processor, memory, graphics card, monitors, the names of your microphones and speakers, and which keyboard or mouse pressed a hotkey (its model number or, when Laurel does not find one, the address Windows uses for the device, which can include its Bluetooth address);
- the name of your antivirus and your firewall, which the recording engine notes when it starts;
- your Laurel settings, with the games you added or ignored;
- the games you played while Laurel was open, when each one opened and closed, its folder and the title of its window;
- the names of the files of your clips, screenshots and sessions, how long each session was, the moment of each marker in it, and the Steam achievements you unlocked;
- in some cases, the path of another program, such as one that was in full screen when a clip could not be saved, and of files that your game stores keep about the games they installed.

**What the .zip does not have:** clips, screenshots, sessions, sound, passwords, your Steam account, or what you type, other than Laurel's own hotkeys.

**What it hides:** the name of your Windows account, in the path of your user folder. Your name stays if that folder has another name, which can happen when the account was renamed, and if it is somewhere else, such as in the name of a microphone or of a folder you made.

The files are plain text: you can open the `.zip` and read all of it before you send it. If you attach it to an issue on GitHub, anyone can read it.

## This page

It was checked on 2026-12-23, in the code and in a running Laurel 1.1.0-rc.1, with WebView2 159. If Laurel starts to make another request, this page changes with it.

---

# Privacidade

*[In English](#privacy)*

O Laurel não tem conta, não tem anúncios e não tem telemetria própria. Seus clipes, seus jogos gravados, sua voz e suas configurações ficam no seu PC. Algumas consultas vão para a internet enquanto o Laurel roda, e esta página lista todas.

Quem recebe uma consulta vê o seu endereço de rede (IP), como em qualquer acesso à internet. Para achar cada endereço, o seu PC pergunta ao serviço de DNS definido no Windows, como faz com qualquer programa.

## O que vai para a internet

### Uma versão nova: GitHub

- **Quando:** cerca de 15 segundos depois de o Laurel abrir, quando você clica em **Verificar agora** e quando você liga ou desliga **Receber versões de teste**.
- **Quem recebe:** o GitHub, onde o Laurel é publicado (`github.com` e `release-assets.githubusercontent.com`).
- **O que vai:** o pedido de um arquivo público pequeno, que diz qual é a versão mais nova, e de um segundo, se você recebe versões de teste. Ele leva o nome do atualizador que o Laurel usa, `tauri-plugin-updater`, e a versão dele. Não diz qual Laurel você tem, e nada nele é sobre você, seu PC ou seus clipes.
- **Se você clicar em Instalar e reiniciar:** o Laurel baixa o instalador da versão nova do mesmo lugar. Ele nunca faz isso sozinho.
- **A conferência do certificado:** antes de confiar na resposta do GitHub, o Laurel faz o Windows conferir se os certificados do GitHub ainda valem. Quando o Windows não tem uma resposta recente, ele pergunta às empresas que os emitiram: hoje, a Sectigo (`ocsp.sectigo.com`) e, para o servidor de arquivos do GitHub, a Let's Encrypt (`lencr.org`). O que lemos da consulta à Sectigo tem só de qual certificado se trata. A consulta à Let's Encrypt baixa a lista dela de certificados que não valem mais; não a vimos acontecer, porque o Windows já tinha a lista.
- **Como desligar:** **Configurações > Sobre > Verificar atualizações**, o que também para a conferência do certificado. Depois disso, o Laurel só consulta quando você clica em **Verificar agora**.

### A raridade de uma conquista: Valve

- **Quando:** quando o Laurel começa a gravar um jogo da Steam e os clipes das conquistas da Steam estão ligados, como já vêm. O Laurel guarda a resposta e só volta a perguntar sobre aquele jogo depois de uma semana.
- **Quem recebe:** a Valve, dona da Steam (`api.steampowered.com`).
- **O que vai:** o número do jogo na Steam, para saber a porcentagem de jogadores que têm cada conquista, e o nome `Laurel`. Não vai a sua conta da Steam nem as suas conquistas.
- **Como desligar:** **Configurações > Clipes automáticos > Clipes das conquistas da Steam**. Para deixar só um jogo de fora, desligue-o na lista da mesma página.

O Laurel fica sabendo das conquistas que você desbloqueia pela Steam que já está aberta no seu PC. Para isso, ele se conecta à Steam como parte do jogo que você está jogando. O que a Steam manda para a Valve depende dela, e isso nós não conferimos.

### A janela do Laurel: Microsoft

A janela do Laurel é desenhada pelo **Microsoft Edge WebView2**, uma parte do Windows que muitos programas usam. O WebView2 faz consultas próprias à Microsoft. O Laurel não pede essas consultas e não usa as respostas.

- **Quando:** quando o Laurel abre, cerca de um minuto depois e de tempos em tempos enquanto ele está aberto.
- **Quem recebe:** a Microsoft (`config.edge.skype.com`, para as configurações do WebView2; `edge.microsoft.com` e `msedge.b.tlu.dl.delivery.mp.microsoft.com`, para atualizar partes dele, como as listas de certificados revogados).
- **O que vai:** as versões do WebView2, das partes dele e do Windows, o tipo do processador, a quantidade de memória, o seu idioma, quando o Laurel usou o WebView2 pela primeira vez e um número aleatório que identifica o WebView2 do Laurel no seu PC. Não achamos nada do Laurel nas consultas que conseguimos ler: nenhum clipe, nenhum jogo, nenhum nome de arquivo.
- **O que não conseguimos ler:** o WebView2 também se conecta a um servidor da Microsoft com um certificado de `outlook.com`. A conexão é cifrada, e o WebView2 não a mostra no próprio log, então não sabemos o que ela leva.
- **Dados de diagnóstico:** a Microsoft diz que o WebView2 também manda dados de diagnóstico, conforme a configuração **Dados de diagnóstico** do Windows, e um relatório se ele fechar por causa de um erro. Veja [Data and privacy in WebView2](https://learn.microsoft.com/microsoft-edge/webview2/concepts/data-privacy), em inglês.
- **Como desligar:** o Laurel não tem uma opção para isso. No Windows, **Configurações > Privacidade e segurança > Diagnóstico e comentários** limita os dados de diagnóstico.

### Só quando você pede, ou ao instalar

- **Abrir no GitHub**, **O que mudou** e **Abrir página de privacidade** abrem uma página no seu navegador.
- O instalador já traz o que o Laurel precisa. Se o seu PC não tem o WebView2, que o Windows 11 já traz, o instalador da própria Microsoft o baixa da Microsoft.

## O que fica no seu PC

- **Os clipes, as capturas de tela e as sessões inteiras,** na pasta de captura que você escolheu. O Laurel nunca os envia. Eles só saem do seu PC se você os compartilhar.
- **O que você excluiu,** em **Excluídos recentemente**, pelo número de dias que você escolheu. Fica numa pasta oculta chamada `.deleted`, dentro da pasta de captura.
- **Os dados do próprio Laurel,** em `%LOCALAPPDATA%\dev.laurel.app`: suas configurações, a lista dos seus clipes e das suas sessões, com as etiquetas e os marcadores, as miniaturas e as imagens pequenas da linha do tempo, as porcentagens das conquistas, os logs e os arquivos do WebView2.

Se você desinstalar o Laurel, os clipes, as capturas de tela e as sessões ficam, inclusive os que ainda estão na `.deleted`: esvazie **Excluídos recentemente** antes, se não os quiser. Os dados do próprio Laurel só saem se você marcar a caixa que os apaga.

## O que os logs mostram

O Laurel anota o que faz, para ajudar a achar um problema. Os logs ficam no seu PC, e ninguém os recebe se você não os enviar. **Configurações > Avançado > Salvar logs para enviar** junta tudo num único `.zip` na pasta Downloads, e você decide se o envia.

**O que o .zip tem:**

- o que o Laurel e o motor de gravação fizeram, com a hora de cada linha: as últimas cinco vezes em que o Laurel esteve aberto e, às vezes, outras mais antigas;
- as versões do Laurel e do Windows;
- seu hardware: processador, memória, placa de vídeo, monitores, os nomes dos seus microfones e alto-falantes e qual teclado ou mouse acionou um atalho (o número do modelo ou, quando o Laurel não acha um, o endereço que o Windows usa para o aparelho, que pode incluir o endereço Bluetooth dele);
- o nome do seu antivírus e do seu firewall, que o motor de gravação anota ao iniciar;
- suas configurações do Laurel, com os jogos que você adicionou ou ignorou;
- os jogos que você jogou com o Laurel aberto, quando cada um abriu e fechou, a pasta dele e o título da janela;
- os nomes dos arquivos dos seus clipes, das suas capturas de tela e das suas sessões, quanto durou cada sessão, o momento de cada marcador dela e as conquistas da Steam que você desbloqueou;
- em alguns casos, o caminho de outro programa, como um que estava em tela cheia quando um clipe não pôde ser salvo, e de arquivos que as suas lojas de jogos guardam sobre os jogos instalados.

**O que o .zip não tem:** clipes, capturas de tela, sessões, som, senhas, a sua conta da Steam ou o que você digita, fora os atalhos do próprio Laurel.

**O que ele esconde:** o nome da sua conta do Windows, no caminho da sua pasta de usuário. O seu nome fica se essa pasta tem outro nome, o que pode acontecer quando a conta foi renomeada, e se ele aparece em outro lugar, como no nome de um microfone ou de uma pasta que você criou.

Os arquivos são texto simples: você pode abrir o `.zip` e ler tudo antes de enviar. Se você o anexar a uma issue no GitHub, qualquer pessoa pode ler.

## Esta página

Foi conferida em 2026-12-23, no código e num Laurel 1.1.0-rc.1 em execução, com o WebView2 159. Se o Laurel passar a fazer outra consulta, esta página muda junto.
