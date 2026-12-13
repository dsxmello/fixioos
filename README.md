# fixioOS (Rust)

Reescrita do fixioOS em Rust com [Dioxus](https://dioxuslabs.com): um código só para **web**, **desktop (Windows/Linux)** e **servidor**.
O banco continua sendo o Postgres do Supabase; o acesso usa o token do usuário, então as políticas RLS seguem valendo.

## Privacidade e segurança
- Nenhuma chave ou URL no código: o servidor lê `SUPABASE_URL` e `SUPABASE_ANON_KEY` do ambiente (veja `.env.example`).
- O cliente (navegador/desktop) nunca recebe as chaves do Supabase nem os tokens: a sessão fica num cookie `HttpOnly; Secure; SameSite=Strict`, renovado pelo servidor antes de expirar. "Sair" revoga a sessão no Supabase.
- No desktop o cookie fica só na memória do app: fechar o app encerra a sessão.
- Erros de login são genéricos (não revelam se o e-mail existe).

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
- [x] Login, sessão persistente segura e logout
- [x] Ordens de serviço: lista (busca, filtro, paginação), nova OS com itens, detalhe, histórico e troca de status
- [x] Caixa: abrir (com ajuste de abertura), lançamentos, esperado por forma e fechamento com conferência (RPC `close_cash_flow`)
- [x] Entrega da OS: várias formas de pagamento, taxa da maquininha repassada ou não, parcelas, cashback (resgate e acúmulo) e fiado; valores recalculados no servidor
- [x] OS: edição completa (cliente, aparelho, senha PIN/padrão, checklist, laudo, itens com situação de compra, técnico, prazo, garantia, observações, remover fotos), re-orçamento automático e lucro dos lançamentos recalculado
- [ ] OS: upload de fotos, impressão, link público de acompanhamento
- [ ] Caixa: sangria/suprimento, resumo de fechamento
- [ ] Demais módulos (PDV, financeiro, contratos, estoque, loja, cobrança, push, IA)
