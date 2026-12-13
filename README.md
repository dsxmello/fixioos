# fixioOS (Rust)

Reescrita do fixioOS em Rust com [Dioxus](https://dioxuslabs.com): um código só para **web**, **desktop (Windows/Linux)** e **servidor**.
O banco continua sendo o Postgres do Supabase; o acesso usa o token do usuário, então as políticas RLS seguem valendo.

## Privacidade e segurança
- Nenhuma chave ou URL no código: o servidor lê `SUPABASE_URL` e `SUPABASE_ANON_KEY` do ambiente (veja `.env.example`).
- O cliente (navegador/desktop) nunca recebe as chaves do Supabase nem os tokens: a sessão fica num cookie `HttpOnly; Secure; SameSite=Strict`, renovado pelo servidor antes de expirar. "Sair" revoga a sessão no Supabase.
- No desktop o cookie fica só na memória do app: fechar o app encerra a sessão.
- Erros de login são genéricos (não revelam se o e-mail existe).
- `SUPABASE_SERVICE_ROLE_KEY` (opcional) só é usada para criar login de funcionário e trocar a senha dele; todo o resto usa o token do usuário.
- A página pública de acompanhamento (`/tracking/:token`) só envia ao navegador o que o cliente pode ver (sem senha do aparelho nem documentos).

## Preparar o ambiente
```sh
# Arch: biblioteca do desktop + alvo WebAssembly
sudo pacman -S webkit2gtk-4.1 rust-wasm      # ou: rustup target add wasm32-unknown-unknown
cargo install dioxus-cli                     # comando `dx`
cp .env.example .env                         # preencha com os dados do seu projeto
```

## Rodar
```sh
set -a; . ./.env; set +a
dx serve --platform web        # web + servidor em http://localhost:8080
dx serve --platform desktop    # app desktop
cargo test --features server   # testes
```
Desktop apontando para um servidor publicado: `FIXIOOS_SERVER_URL=https://seu-servidor dx bundle --platform desktop`.

## Status da migração
- [x] Login (e-mail/senha e Google), recuperação de senha, sessão persistente segura e logout
- [x] Painel do dia
- [x] Ordens de serviço: lista, nova OS, detalhe, histórico, status, edição completa, re-orçamento, entrega com pagamento, impressão
- [x] Acompanhamento público e aprovação do orçamento pelo cliente
- [x] Orçamentos (com envio por WhatsApp), mesa de reparo, encomendas de peças (com pagamento ao fornecedor)
- [x] Caixa (abrir, conferir, fechar) e PDV com cashback
- [x] Financeiro: sangria/suprimento/despesa, despesas fixas, caixas fechados, relatório por período
- [x] Clientes, fornecedores, estoque e serviços
- [x] Avisos, agenda
- [x] Configurações: dados da loja, cashback, taxas da maquininha, equipe e troca de loja
- [x] Contratos: cadastro, documento, assinatura desenhada, pagamento/nota/entrega, formulário e assinatura do cliente pelo link
- [x] Loja online: página pública, produtos, serviços, pedido de orçamento, vitrine e pedidos do site
- [x] Fotos da OS (no app e pelo celular via link)
- [x] Notificações push e rotina de avisos (a cada 30 min, no próprio servidor)
- [x] IA (Gemini): OS por texto/fala, assistente, análise de estoque, textos da OS
- [x] Primeiro acesso (configurar a loja), películas compatíveis, painel admin
- Sem cobrança: o sistema é gratuito. Aplique a migration `0023_free_access` no banco para nenhuma loja ser bloqueada.