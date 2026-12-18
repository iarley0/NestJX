# NestJX — Rust-powered NestJS

> **The NestJS you love. Powered by Rust.**

| Campo | Detalhe |
| :--- | :--- |
| **Nome do projeto** | NestJX |
| **Nome do repositório** | `nestjx/nestjx` |
| **Pacote principal** | `@nestjx/platform-rust` |
| **Licença sugerida** | MIT |
| **Categoria** | Open source, Backend Infrastructure, Developer Tools, Native HTTP Runtime |

**Descrição para o GitHub:**
A high-performance, Rust-powered HTTP platform for NestJS. Keep your TypeScript code, leverage native Rust infrastructure, and reduce runtime overhead without rewriting your application.

*Nota: O nome é provisório; a disponibilidade do repositório, dos pacotes npm e da marca ainda precisa ser validada.*

## 1. A ideia do projeto

O NestJX seria uma infraestrutura de execução de alta performance para aplicações NestJS, utilizando Rust para assumir progressivamente responsabilidades que hoje pertencem à camada HTTP do ecossistema Node.js.

A proposta não é criar um novo framework, mas potencializar um framework existente, preservando sua experiência de desenvolvimento. O desenvolvedor continuaria utilizando TypeScript, controllers, services, modules, decorators, guards, pipes, interceptors e injeção de dependências.

### Principais objetivos

- Executar aplicações NestJS utilizando um servidor HTTP nativo em Rust.
- Manter a compatibilidade com o ecossistema NestJS e npm.
- Aumentar o throughput e reduzir a latência.
- Reduzir o consumo de memória, quando tecnicamente possível.
- Permitir a migração com poucas alterações no código.
- Futuramente, oferecer um runtime independente e distribuição em um único executável.

## 2. Arquitetura proposta

```mermaid
flowchart TD
    REQ["HTTP Request"] --> RUST

    subgraph RUST["Native Rust Core"]
        direction TB
        H["Hyper / HTTP"]
        T["Tokio Runtime"]
        R["Routing"]
        C["Connection Management"]
        B["Body Processing"]
        BP["Backpressure"]
    end

    RUST <--> BRIDGE["Node-API Bridge<br/>NAPI-RS · Async dispatch"]
    BRIDGE <--> NEST

    subgraph NEST["NestJS + Node.js"]
        direction TB
        ADAPTER["NestJX HTTP Adapter"]
        CTRL["Controllers"]
        SVC["Services"]
        GP["Guards / Pipes"]
        DI["Dependency Injection"]
    end
```

*Arquitetura inicial: servidor Rust nativo com Node.js preservado para execução da lógica de negócio.*

Essa arquitetura é tecnicamente plausível porque o NestJS já oferece uma abstração para adaptadores HTTP através do `AbstractHttpAdapter`. O NAPI-RS também permite construir extensões nativas em Rust e realizar comunicação assíncrona entre threads Rust e JavaScript.

## 3. Experiência do desenvolvedor

A meta é permitir que uma aplicação existente utilize o NestJX alterando principalmente o bootstrap.

### Instalação

```bash
npm install @nestjx/platform-rust
```

### Exemplo de `main.ts`

```typescript
import { NestFactory } from '@nestjs/core';
import { RustAdapter } from '@nestjx/platform-rust';
import { AppModule } from './app.module';

async function bootstrap() {
  const app = await NestFactory.create(
    AppModule,
    new RustAdapter({
      maxConnections: 10000,
      requestTimeout: 30000,
    }),
  );

  await app.listen(3000);
}

bootstrap();
```

O restante da aplicação deveria permanecer inalterado, dentro do conjunto de funcionalidades oficialmente suportadas.

### CLI futura (proposta)

Futuramente, o projeto poderia oferecer sua própria CLI:

```bash
nestjx dev
nestjx build
nestjx start
nestjx benchmark
nestjx doctor
```

*Essas APIs são propostas para implementação, não funcionalidades já disponíveis.*

## 4. Stack tecnológica

| Tecnologia | Responsabilidade |
| :--- | :--- |
| **Rust** | Núcleo nativo |
| **Tokio** | Runtime assíncrono e concorrência |
| **Hyper** | Servidor HTTP |
| **Matchit** | Roteamento HTTP |
| **NAPI-RS** | Comunicação Rust e Node.js |
| **Serde** | Serialização no núcleo Rust |
| **Bytes** | Manipulação eficiente de buffers |
| **TypeScript** | Adaptador e SDK |
| **NestJS** | Framework de aplicação |
| **pnpm Workspaces** | Monorepo JavaScript |
| **Cargo Workspaces** | Monorepo Rust |
| **Vitest** | Testes TypeScript |
| **Autocannon / k6** | Benchmarks e carga |
| **GitHub Actions** | CI/CD |
| **V8 / deno_core** | Pesquisa futura de runtime independente |

## 5. Roadmap de desenvolvimento

| Etapa | Versão | Escopo |
| :--- | :--- | :--- |
| **01** | **v0.1 — Proof of Concept** *(Prioridade inicial)* | Servidor HTTP Rust, integração NAPI-RS, adaptador NestJS, rotas GET e POST, JSON, parâmetros e comunicação assíncrona. |
| **02** | **v0.2 — NestJS Compatibility** | Guards, pipes, interceptors, exception filters, middleware suportado, autenticação, CORS, Swagger e testes de conformidade. |
| **03** | **v0.3 — Performance Engine** | Otimização da comunicação Rust/JS, buffers, filas limitadas, gerenciamento de conexões, backpressure e profiling. |
| **04** | **v0.5 — Production Readiness** | HTTP/2, TLS, streaming, graceful shutdown, observabilidade, segurança e distribuição de binários pré-compilados. |
| **05** | **v1.0 — Stable Platform** | Compatibilidade documentada, CLI, documentação completa, ferramentas de migração e publicação estável no npm. |
| **06** | **v2.0 — Standalone Runtime (experimental)** | Pesquisa de V8 embarcado, compatibilidade Node.js, empacotamento e execução independente. Condicionado à viabilidade técnica. |

## 6. Estrutura do repositório

```text
nestjx/
├── .github/
│   ├── workflows/
│   │   ├── ci.yml
│   │   ├── release.yml
│   │   └── benchmarks.yml
│   └── ISSUE_TEMPLATE/
│
├── crates/
│   ├── nestjx-core/
│   ├── nestjx-http/
│   ├── nestjx-router/
│   └── nestjx-napi/
│
├── packages/
│   ├── platform-rust/
│   ├── native/
│   ├── cli/
│   └── testing/
│
├── examples/
│   ├── hello-world/
│   ├── rest-api/
│   ├── authentication/
│   └── postgres-api/
│
├── benchmarks/
│   ├── nestjs-express/
│   ├── nestjs-fastify/
│   ├── nestjs-node/
│   ├── nestjx/
│   ├── scripts/
│   └── results/
│
├── tests/
│   ├── integration/
│   ├── compatibility/
│   ├── e2e/
│   └── stress/
│
├── docs/
│   ├── architecture.md
│   ├── compatibility.md
│   ├── performance.md
│   ├── migration.md
│   └── roadmap.md
│
├── Cargo.toml
├── Cargo.lock
├── package.json
├── pnpm-workspace.yaml
├── rust-toolchain.toml
├── pnpm-lock.yaml
├── AGENTS.md
├── CONTRIBUTING.md
├── SECURITY.md
├── CHANGELOG.md
├── LICENSE
└── README.md
```

## 7. Metas de performance

Eu estabeleceria metas de engenharia ambiciosas, mas sem transformá-las em promessas públicas antes de executar os benchmarks.

| Métrica | Meta | Observação |
| :--- | :--- | :--- |
| **Throughput** | +30–100% | Meta exploratória |
| **Consumo de RAM** | −10–30% | Meta exploratória |
| **Latência p99** | −20–40% | Meta exploratória |
| **Linguagem da aplicação** | TypeScript | Sem necessidade de aprender Rust |

Esses percentuais são objetivos hipotéticos de pesquisa, não estimativas comprovadas. O NestJX poderia inclusive apresentar desempenho inferior inicialmente, devido ao custo da comunicação entre Rust e JavaScript.

Além disso, o NestJS já possui um `NodeAdapter` oficial otimizado, além do Express e Fastify. Portanto, superar apenas o Express não seria suficiente para demonstrar a competitividade da ferramenta.

## 8. Posicionamento competitivo

| Característica | NestRS | Encore.ts | NestJX (proposto) |
| :--- | :--- | :--- | :--- |
| **Aplicação em TypeScript** | Não | Sim | Sim |
| **Servidor HTTP em Rust** | Sim | Sim, na arquitetura híbrida | Sim |
| **Utiliza o NestJS original** | Não | Não como plataforma nativa integral | Sim |
| **Preserva controllers existentes** | Não | Parcial, via integração | Objetivo |
| **Preserva DI do NestJS** | Não | Via integração | Objetivo |
| **Exige aprender Rust** | Sim | Não | Não |
| **Executável independente** | Sim | Depende da distribuição | Futuramente |

## 9. Identidade e posicionamento do projeto

### Conceito visual preliminar

- **Símbolo:** Hexágono com a letra **N** estilizada em rosa/vermelho (referência ao NestJS) combinada com uma seta apontando para a direita em laranja (referência ao Rust e à ideia de aceleração).
- **Tipografia principal:** **Nest** em branco + **JX** em laranja sobre fundo escuro.
- **Subtítulo:** `RUST-POWERED NESTJS`
- **Slogan:** `The NestJS you love. Powered by Rust.`

*Conceito visual preliminar da identidade do projeto.*

### Paleta de cores

Identidade baseada na combinação das cores associadas ao NestJS e ao Rust:

- **Rosa/Vermelho NestJS** — Destaque primário e identidade herdada do NestJS.
- **Laranja Rust** — Acento visual representando o núcleo nativo em Rust.
- **Azul-marinho escuro / Grafite** — Superfície de fundo principal (tema escuro).
- **Branco / Off-white** — Contraste de tipografia e elementos neutros.

### GitHub Topics sugeridos

`rust` `nestjs` `typescript` `nodejs` `performance` `napi-rs` `tokio` `hyper` `native` `http-server` `backend` `web-framework` `developer-tools` `open-source`

## 10. Potencial de diferenciação

O aspecto mais importante desse projeto é que ele não tentaria convencer desenvolvedores a abandonar o NestJS. Pelo contrário, aproveitaria toda a comunidade existente.

A mensagem de lançamento seria:

> Don't rewrite your backend. Accelerate it.

Acredito que essa seja uma proposta de adoção potencialmente mais simples que a do RustJX, justamente porque não exige uma mudança de linguagem na lógica de negócio.

Minha recomendação é começar exclusivamente pelo **NestJX Native HTTP Adapter**, validar sua compatibilidade e medir seus ganhos reais. O runtime independente deve ser uma evolução condicionada aos resultados, não uma obrigação inicial.

O maior diferencial do projeto não seria simplesmente utilizar Rust, mas conseguir oferecer performance nativa sem sacrificar a produtividade que tornou o NestJS popular.
