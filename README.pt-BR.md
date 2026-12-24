# Laurel

*[In English](README.md)*

**Um gravador de clipes de jogos para Windows, gratuito e de código aberto. Sem anúncios, sem conta e com todos os recursos incluídos.**

O Laurel guarda os últimos segundos do jogo que você está jogando. Quando acontece algo bom, aperte **F8** e isso vira um clipe. Ele acha os seus jogos sozinho, grava o som do jogo separado da sua voz e deixa tudo no seu PC.

![A biblioteca do Laurel, com clipes e capturas de tela de Balatro, ARC Raiders, Deadlock e Overwatch agrupados por dia](docs/images/library.pt-BR.webp)

- **Nada para configurar antes de jogar.** O Laurel acha os jogos da Steam, da Epic, da Riot e da Xbox, e alguns de fora dessas lojas, como o Minecraft. Ele começa a gravar quando um jogo abre e para quando ele fecha. Se algum ficar de fora, você pode adicioná-lo.
- **Sua voz numa faixa só dela.** Cada clipe tem uma faixa com o som do jogo, outra com o seu microfone e uma com os dois. O Discord e a música ficam de fora, a não ser que você queira.
- **Clipes das suas conquistas da Steam.** Quando você desbloqueia uma que poucos jogadores têm, o Laurel salva o clipe sozinho.
- **O jogo inteiro, se você quiser.** A partir da versão 1.1.0, o Laurel também pode gravar cada jogo do começo ao fim. Aí o **F8** marca o momento na gravação, e você corta os clipes depois. Isso vem desligado.
- **Uma biblioteca para achar os clipes depois.** Busque, filtre por jogo, ponha etiquetas e use **Manter** nos que o limite de espaço não pode remover.

![O visualizador, com o corte de um clipe de Balatro em volta do momento em que uma conquista foi desbloqueada](docs/images/trim.pt-BR.webp)

**Corte e compartilhe.** Arraste as duas alças até o trecho que você quer e salve. **Copiar arquivo** copia o clipe, e aí é só colar no Discord.

![O visualizador, com as etiquetas de um clipe de ARC Raiders abertas](docs/images/tags.pt-BR.webp)

**Etiquetas.** O Laurel traz 12, como **Clutch**, **Engraçado** e **Vacilo**, e você pode criar as suas.

## Download

**[Baixe a versão mais recente do Laurel](https://github.com/GabriPires/laurel/releases/latest)**. O link sempre abre a versão estável mais nova. Na [página de versões](https://github.com/GabriPires/laurel/releases), as que têm a marca **Pre-release** são de teste: saem antes e podem ter erros.

**Antes de baixar:**

- É preciso ter Windows 10 (versão 2004 ou mais nova) ou Windows 11, de 64 bits.
- **O instalador não é assinado**, então o Windows mostra um aviso antes de abri-lo. O passo 3, abaixo, mostra como passar por ele.
- **O Controle Inteligente de Aplicativos pode impedir o Laurel de abrir.** Se ele estiver ligado no seu Windows 11, leia antes os [Limites conhecidos](#limites-conhecidos).
- **O Laurel só foi testado em placas de vídeo NVIDIA.** Se a sua é AMD ou Intel, [conte como foi](https://github.com/GabriPires/laurel/issues/new?template=3-amd-intel.yml).

**Para instalar:**

1. Abra a página da [versão mais recente](https://github.com/GabriPires/laurel/releases/latest).
2. Na parte **Assets**, baixe o arquivo que termina em `_x64-setup.exe`.
3. Abra o arquivo. Se aparecer **O Windows protegeu o computador**, clique em **Mais informações** e depois em **Executar assim mesmo**.
4. Siga os passos do instalador. O Laurel é instalado só para o seu usuário. O Windows só pede permissão de administrador se faltar no PC o Microsoft Visual C++ Runtime, de que o Laurel precisa para gravar.

Para conferir o arquivo antes de abrir, compare o SHA-256 dele com o da página da versão. No PowerShell, na pasta do download: `Get-FileHash .\Laurel_*_x64-setup.exe`

## Como usar

1. **Abra um jogo.** No topo da janela do Laurel, **Esperando um jogo** muda para **Gravando**, com o nome do jogo.
2. **Aperte F8** para salvar um clipe dos últimos 30 segundos, ou **Shift+F8** para tirar uma captura de tela. Um som avisa que deu certo.
3. **Abra o Laurel** para ver, cortar e compartilhar os seus clipes. Eles também ficam na pasta **Laurel**, dentro da sua pasta **Vídeos**.

Quando você fecha a janela, o Laurel continua na bandeja, ao lado do relógio. Para fechar de vez, clique no ícone dele com o botão direito e escolha **Sair**.

Dá para mudar os atalhos, a duração dos clipes, a qualidade do vídeo, o microfone e a pasta em **Configurações**. Os clipes e as capturas de tela usam até 50 GB e, depois disso, o Laurel remove os mais antigos que você não marcou com **Manter**; o limite fica em **Configurações > Armazenamento**.

**Para gravar jogos inteiros** (a partir da versão 1.1.0), escolha **Sessão inteira** em **Configurações > Gravação > O que gravar**. Durante o jogo, o **F8** põe um marcador na gravação, em vez de salvar um clipe. Quando o jogo fechar, abra a sessão na biblioteca, clique num marcador e salve aquele trecho como um clipe. Com as configurações de vídeo que já vêm no Laurel, uma sessão ocupa cerca de 8,4 GB por hora. A que tem menos de 1 minuto e nenhum marcador é descartada. As sessões têm um limite só delas, também de 50 GB: acima dele, as mais antigas são apagadas de vez, sem passar pela Lixeira, a não ser as que você marcou com **Manter**.

As versões novas aparecem no próprio Laurel e só são instaladas quando você clica em **Instalar e reiniciar**. Para desinstalar, use a lista de aplicativos instalados do Windows: os seus clipes ficam.

O [guia de uso](docs/guia-de-uso.md) explica tudo passo a passo.

## Limites conhecidos

- **O instalador não é assinado.** Nada no arquivo diz ao Windows quem o fez, e por isso o aviso aparece. Baixe o Laurel só da [página de versões](https://github.com/GabriPires/laurel/releases) deste repositório.
- **O Controle Inteligente de Aplicativos pode bloquear o Laurel.** O app **Segurança do Windows** mostra se essa proteção do Windows 11 está ligada. Quando está, ela bloqueia programas sem assinatura que ela não conhece, e não dá para liberar um programa só. Se ela bloquear o Laurel, ele não vai funcionar nesse PC por enquanto. Não desligue a proteção por causa dele.
- **Testado só em NVIDIA.** O Laurel foi feito para gravar também em placas AMD e Intel, mas ninguém nos contou ainda como ele se sai nelas. [Um relato](https://github.com/GabriPires/laurel/issues/new?template=3-amd-intel.yml) ajuda mesmo que tudo tenha dado certo.

## Privacidade

O Laurel não tem conta, anúncios nem telemetria própria. Os seus clipes, os seus jogos gravados, a sua voz e as suas configurações ficam no seu PC.

Enquanto está aberto, ele pergunta ao GitHub se há uma versão nova (nessa hora, o Windows também pode perguntar às empresas que emitiram os certificados do GitHub se eles ainda valem) e, se os clipes das conquistas da Steam estiverem ligados, pergunta à Valve quão raras são as conquistas do seu jogo. Você pode desligar as duas consultas. O Microsoft Edge WebView2, a parte do Windows que desenha a janela do Laurel, também faz consultas próprias à Microsoft, e o Laurel não tem opção para desligá-las. A [página de privacidade](PRIVACY.md#privacidade) diz quem recebe cada consulta e o que sabemos do que vai nela.

## Ajuda

- **Algo deu errado:** veja os [problemas comuns](docs/guia-de-uso.md#problemas-comuns) ou preencha o [formulário de problema](https://github.com/GabriPires/laurel/issues/new?template=1-problem.yml).
- **Você tem uma ideia:** use o [formulário de ideia](https://github.com/GabriPires/laurel/issues/new?template=2-idea.yml).
- **Você achou uma falha de segurança:** não abra uma issue. [Relate-a em particular](SECURITY.md#segurança).
- **Você quer ajudar com código:** leia [como contribuir](CONTRIBUTING.md#como-contribuir-com-o-laurel) antes de escrevê-lo.

## Compilar

O Laurel é escrito em Rust: o motor de gravação (`engine/`), sobre a libobs do OBS Studio; o app (`app/`), com Tauri 2; e um pequeno auxiliar para as conquistas da Steam (`steam/`). Ele é compilado para Windows a partir do Linux, no WSL 2. É preciso ter Rust, `clang`, `lld`, `llvm`, `make`, `gcc` e Python 3.

```bash
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin

# O Laurel numa pasta própria, pronto para rodar, e um zip dela
tools/package.sh

# O instalador
cargo install tauri-cli --version "^2" --locked
tools/installer.sh

# Enquanto você muda o código: compila uma parte e a executa, primeiro o motor
tools/winrun.sh engine --obs -- <pasta-de-trabalho>
tools/winrun.sh app
```

O resultado vai para `%USERPROFILE%\laurel-dev`. Os scripts baixam as versões oficiais do OBS Studio 32.1.2 e do FFmpeg 7.1.1 e conferem o SHA-256 delas; o Laurel não usa um OBS Studio que você tenha instalado. O começo de cada script diz, em inglês, o que ele faz e quais opções tem.

## Licenças

O Laurel está sob a [GPL-2.0-or-later](LICENSE), menos a pasta `steam/`, que está sob a [licença MIT](steam/LICENSE). Os programas e recursos de terceiros estão no [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md). Os jogos das imagens pertencem aos seus donos.

## Feito com IA

O código e os textos do Laurel são escritos com agentes de IA (Claude Code), guiados e testados pelo dono do projeto.

## Medal

O app Medal para PC é a referência do que o Laurel faz. O Laurel não tem código, imagens, sons nem dados do Medal, não muda nem desbloqueia o app do Medal e não usa os servidores dele. O Laurel é um projeto independente, sem ligação com a Medal B.V. e sem apoio ou patrocínio dela.
