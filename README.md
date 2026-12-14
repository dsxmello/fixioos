# fixioOS

Sistema de gestão para assistências técnicas de celulares e eletrônicos: ordens de serviço, orçamentos com aprovação pelo cliente, caixa e PDV, estoque, encomendas de peças, contratos, agenda e uma loja online pública para cada assistência.

Escrito em Rust com [Dioxus 0.7](https://dioxuslabs.com) (fullstack): um só código gera o app **web** (WebAssembly), o app **desktop** (Windows/Linux) e o **servidor** (Axum). Os dados ficam no Postgres do [Supabase](https://supabase.com).

## Funcionalidades

- **Atendimento:** ordens de serviço com checklist, senha do aparelho, fotos e histórico; orçamentos enviados por WhatsApp e aprovados pelo cliente num link público; mesa de reparo em colunas; agenda; contratos de venda com formulário e assinatura do cliente pelo link.
- **Vendas:** PDV com leitor de código de barras e cashback; abertura, conferência e fechamento de caixa; vitrine e loja online com pedidos de orçamento.
- **Cadastros:** clientes, fornecedores, estoque, catálogo de serviços por linha e modelo, películas compatíveis.
- **Gestão:** financeiro (movimentações, despesas fixas, relatórios por período, histórico de caixas), encomendas de peças com pagamento ao fornecedor, equipe, assistente com IA.
- **Avisos:** lembretes automáticos (OS pronta e não retirada, orçamento sem resposta) e notificações push.

## Arquitetura

```
Navegador / Desktop ──► Servidor Rust (Axum, funções de servidor do Dioxus) ──► Supabase (Postgres + Auth)
                         └─ sessão em cookie HttpOnly; chaves só no servidor
```

O servidor consulta o PostgREST com o token do próprio usuário, então as políticas RLS do banco continuam valendo. Páginas públicas (acompanhamento da OS, contrato, loja) usam funções SQL `SECURITY DEFINER` que devolvem só o que o cliente pode ver.

## Requisitos

- Rust estável (edition 2024) com o alvo `wasm32-unknown-unknown`
- [Dioxus CLI](https://dioxuslabs.com/learn/0.7/getting_started) (`dx`)
- Desktop no Linux: `webkit2gtk-4.1` e `xdotool`

```sh
rustup target add wasm32-unknown-unknown
cargo install dioxus-cli
cp .env.example .env    # preencha com os dados do seu projeto Supabase
```

## Rodar

```sh
set -a; . ./.env; set +a
dx serve --platform web          # web + servidor em http://localhost:8080
dx serve --platform desktop      # app desktop
cargo test --features server     # testes
```

Build de produção:

```sh
dx build --platform web --release        # gera target/dx/fixioos/release/web (binário server + public/)
PORT=8080 IP=0.0.0.0 ./target/dx/fixioos/release/web/server
```

Desktop apontando para um servidor publicado: `FIXIOOS_SERVER_URL=https://seu-servidor dx bundle --platform desktop`.

## Variáveis de ambiente

Só o servidor lê estas variáveis; nenhuma chega ao navegador. Modelo em [`.env.example`](.env.example).

| Variável | Uso |
|---|---|
| `SUPABASE_URL`, `SUPABASE_ANON_KEY` | Obrigatórias. Projeto Supabase. |
| `PUBLIC_URL` | Endereço público do app, usado nos links enviados aos clientes. |
| `SUPABASE_SERVICE_ROLE_KEY` | Opcional. Só para criar logins de funcionários e trocar senhas. |
| `GEMINI_API_KEY` | Opcional. Recursos de IA. |
| `VAPID_PUBLIC_KEY`, `VAPID_PRIVATE_KEY`, `VAPID_SUBJECT` | Opcionais. Notificações push. |
| `COOKIE_INSECURE` | Só em desenvolvimento sem HTTPS (ex.: testar no celular pela rede local). Nunca em produção. |

## Modo demonstração

O botão **"Ver demonstração (sem cadastro)"** no login cria uma loja de exemplo com clientes, OS, estoque, contratos e vitrine fictícios. Tudo fica na memória do servidor (`src/demo.rs`), que responde como um PostgREST simplificado e reproduz as funções SQL usadas pelo app (caixa, pagamento a fornecedor, aprovação de orçamento, loja pública, contratos por link).

- Nada é gravado no Supabase; a sessão some após 2 h sem uso.
- Upload de fotos, IA, equipe e troca de senha ficam bloqueados na demonstração.

Serve para apresentar o sistema e para testar telas e animações sem uma conta real.

## Estrutura

| Módulo | Responsabilidade |
|---|---|
| `main.rs` | Rotas, tela de login e montagem do app |
| `api.rs` | Sessão (cookie), acesso ao Supabase e funções de servidor compartilhadas |
| `demo.rs` | Backend em memória do modo demonstração (só no servidor) |
| `layout.rs` | Estrutura da página: menu lateral, barra inferior e folha "Mais" no celular, tema |
| `ui.rs` | Componentes reutilizáveis: campos, diálogos de confirmação, estados vazios |
| `dashboard.rs` | Visão geral do dia |
| `os.rs`, `flow.rs` | Ordens de serviço, orçamentos, mesa de reparo e encomendas de peças |
| `pdv.rs`, `cash.rs`, `financial.rs`, `pay.rs` | Frente de caixa, caixa, financeiro e regras de recebimento (taxas, cashback) |
| `inventory.rs`, `contacts.rs`, `onboarding.rs` | Estoque, catálogo de serviços, clientes, fornecedores e películas |
| `contracts.rs` | Contratos de venda, formulário e assinatura do cliente |
| `storefront.rs`, `public.rs`, `photos.rs` | Loja online e páginas públicas (acompanhamento da OS, envio de fotos) |
| `notices.rs`, `push.rs` | Avisos, agenda e notificações push |
| `settings.rs`, `admin.rs`, `auth.rs` | Configurações, painel administrativo e recuperação de senha |
| `ai.rs`, `search.rs`, `import.rs`, `calc.rs` | Assistente de IA, pesquisa global, importação da lista do fornecedor e calculadora de preço |

Estilos em `assets/main.css` e tokens de cor do Material 3 em `assets/theme.css`; fontes e ícones são servidos pelo próprio app.

## Segurança

- O cliente nunca recebe as chaves do Supabase nem os tokens: a sessão fica num cookie `HttpOnly; Secure; SameSite=Strict`, renovado pelo servidor antes de expirar. "Sair" revoga a sessão no Supabase.
- No desktop o cookie fica só na memória do app: fechar o app encerra a sessão.
- Erros de login são genéricos (não revelam se o e-mail existe). Erros do banco aparecem para o usuário como mensagens seguras; o detalhe fica só no log do servidor.
- A página pública de acompanhamento (`/tracking/:token`) só envia o que o cliente pode ver: sem senha do aparelho nem documentos.

## Interface

Segue o Material 3, como a versão publicada: tema claro e escuro com várias cores, transições de página, entrada em cascata dos cartões, onda de toque e diálogos com animação de entrada e saída. Há um modo de desempenho que reduz as animações em aparelhos mais fracos, e `prefers-reduced-motion` é respeitado.

## Banco de dados

O esquema fica em [`supabase/migrations/`](supabase/migrations/): tabelas, políticas RLS por loja, índices e as funções SQL com as regras de negócio sensíveis (transições de status da OS, caixa, pagamento a fornecedor, páginas públicas). Aplique os arquivos em ordem num projeto Supabase novo, pelo SQL Editor ou com a CLI:

```sh
supabase link --project-ref <seu-projeto>
supabase db push
```

A migration `0023_free_access` libera o acesso de todas as lojas (o sistema não tem cobrança).

## Licença

Código sob a [licença MIT](LICENSE). As fontes em `assets/fonts/` mantêm as licenças próprias: Plus Jakarta Sans (SIL Open Font License 1.1) e Material Symbols (Apache 2.0).
