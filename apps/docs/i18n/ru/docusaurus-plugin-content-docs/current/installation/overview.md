---
sidebar_position: 1
---

import Tabs from '@theme/Tabs';
import TabItem from '@theme/TabItem';

# Обзор установки

Начните с **Remote** — рекомендуемого режима Lingva. Создайте учётную запись и проект в рабочем пространстве, подключите SDK и доставляйте опубликованные переводы в приложение. Используйте **Local** только для автономной доставки или ресурсов, которые должны оставаться в репозитории.

В разделе **[Варианты интеграции](/installation/integration-paths)** приведены полные шаги Remote и запасные локальные варианты.

## Начало работы {#get-started}

Lingva CLI **0.1.10** доступен в реестрах пакетов и в виде готовых архивов.
[npm](https://www.npmjs.com/package/@lingva/cli/v/0.1.10) · [PyPI](https://pypi.org/project/lingva-cli/0.1.10/) ·
[Загрузки на GitHub](https://github.com/usausoft/lingva/releases/tag/cli/v0.1.10) ·
[SHA256SUMS](https://github.com/usausoft/lingva/releases/download/cli/v0.1.10/SHA256SUMS)

Установите самостоятельный CLI одним из способов ниже. Он включает собственную
среду выполнения.

### Homebrew (macOS и Linux) {#homebrew}

Homebrew устанавливает готовый двоичный файл Lingva CLI для macOS или Linux.
[Репозиторий Homebrew](https://github.com/usausoft/homebrew-tap)

```bash
brew install usausoft/tap/lingva
```

### Cargo {#cargo}

Установите инструменты Rust и соберите Lingva CLI **0.1.10** из исходного кода с
версиями зависимостей из опубликованного `Cargo.lock`. [Релиз на crates.io](https://crates.io/crates/lingva/0.1.10)

```bash
cargo install lingva --version 0.1.10 --locked
```

### Прямые установщики {#direct-installers}

Установщики ниже скачивают движок версии 0.1.10 из публичного канала двоичных
файлов npm и проверяют его контрольную сумму.

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://unpkg.com/@lingva/cli@0.1.10/lingva-installer.sh |
  LINGVA_CLI_VERSION=0.1.10 sh
```

Windows PowerShell:

```powershell
$env:LINGVA_CLI_VERSION = "0.1.10"
irm https://unpkg.com/@lingva/cli@0.1.10/lingva-installer.ps1 | iex
```

### Проверка CLI {#verify-cli}

После установки проверьте версию и список доступных команд для работы с
документами. Для этого релиза первая команда выводит `lingva 0.1.10`.

```bash
lingva --version
lingva document --help
```

Для объявления файлов переводов и команды `lingva document` нужен CLI
**0.1.8** или новее.
Для самостоятельного CLI используйте переносимые конфигурации YAML или JSON.
Для исполняемых конфигураций JavaScript и TypeScript используйте адаптер npm.
[Справочник CLI](./cli.md)

### Среда выполнения приложения {#application-runtime}

Установите пакет среды выполнения, который использует приложение.

<Tabs groupId="package-manager">
  <TabItem value="pnpm" label="pnpm" default>

```bash
pnpm add @lingva/js
```

  </TabItem>
  <TabItem value="yarn" label="yarn">

```bash
yarn add @lingva/js
```

  </TabItem>
  <TabItem value="npm" label="npm">

```bash
npm install @lingva/js
```

  </TabItem>
</Tabs>

Для сервисов на Python установите опубликованную среду выполнения Python:

```bash
python -m pip install "lingva-sdk[http]"
```

В **[руководстве по Python](./python.md)** описаны локальная синхронизация,
получение и отправка переводов на платформу, автоматизация CI и загрузка пакетов
переводов во время выполнения.

## Подключите Remote {#connect-remote}

После создания проекта войдите в CLI и выберите **один** SDK для приложения:

```bash
lingva auth login
lingva init --mode remote --sdk vanilla
lingva check
```

Замените `vanilla` на `react`, `next`, `angular`, `vue`, `svelte` или `python`. Установите соответствующий пакет среды выполнения перед использованием адаптера. Для Python используйте `lingva-sdk[http]`; для JavaScript — пакет `@lingva/<framework>`.

Вход получает метаданные OAuth из `https://lingva.dev`; для другого окружения используйте `--platform-url`. Init по умолчанию использует Remote, обнаруживает доступные проекты и предлагает выбор, если их несколько.

Каждый SDK создаёт переносимый `lingva.config.yaml` и файлы переводов. Варианты JavaScript также создают `.lingva/generated/runtime.ts` и адаптер фреймворка, например `src/lingva/provider.tsx` для React/Next. Удалённая настройка не создаёт локальный `.lingva/generated/project.ts`.

Откройте `/app/projects/<project-id>` → **Consumer application setup**. Проверьте окружение, адреса публикации и пакетов, создайте SDK-ключ с правом `delivery:read` и настройте его в адаптере среды выполнения. Используйте синтаксис переменных окружения вашего сборщика. Учётные данные публикации должны оставаться только в CLI или на сервере.

Подготовьте переводы в `.lingva/translations/{locale}.json`, затем проверьте и опубликуйте их:

```bash
lingva check
lingva push --invalidate
```

Push использует адрес публикации из конфигурации. Если его нужно задать явно, скопируйте URL из панели настройки и передайте `--api-url`. Проверьте загрузку опубликованной локали приложением с SDK-ключом только для чтения.

Чтобы проверить начальные файлы до записи, выполните `lingva init --mode remote --sdk vanilla --dry-run --format text` в новом проекте. Для существующей конфигурации проверьте изменения вручную; не перезаписывайте рабочие файлы через `--force`.

## Запасной вариант: только Local {#local-only-fallback}

Используйте Local, если приложению нужна доставка из репозитория без учётной записи Lingva. Для нового проекта явно отключите Remote:

```bash
lingva init --mode local --no-auth --sdk vanilla
lingva sync
lingva check
```

Выберите свой SDK вместо `vanilla`. В локальном режиме JavaScript создаётся `.lingva/generated/project.ts` с импортами ресурсов. Этот файл используется только в локальных примерах; для Remote используйте сгенерированный адаптер без импорта локального проекта. Сохраните переводы и проверьте конфигурацию перед сменой режима.

## Текущая модель пакетов {#current-package-model}

| Пакет                | Описание                                                                           | Когда использовать                                                       |
| -------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `@lingva/core`       | Типизированные примитивы проекта, среды выполнения, проверки, манифеста и доставки | Инструменты и расширенная настройка                                      |
| `@lingva/js`         | Обёртка среды выполнения без привязки к фреймворку                                 | Браузерные скрипты, интерфейсы на основе конфигурации, статические сайты |
| `@lingva/react`      | Провайдер и хуки для React                                                         | Приложения React и Next.js                                               |
| `@lingva/next`       | Тонкий адаптер над средой выполнения React                                         | Приложения Next.js, которым нужна отдельная точка входа фреймворка       |
| `@lingva/angular`    | Внедрение зависимостей, сигналы и SSR с изоляцией запросов                         | Angular-приложения на самостоятельных компонентах, модулях и с SSR       |
| `@lingva/vue`        | Плагин Vue, Composition API и SSR с изоляцией запросов                             | Приложения Vue 3 и Nuxt                                                  |
| `@lingva/svelte`     | Типизированные хранилища и серверные функции с изоляцией запросов                  | Приложения Svelte 5 и SvelteKit                                          |
| `@lingva/docusaurus` | Тонкий адаптер над средой выполнения JS                                            | Сайты Docusaurus и порталы документации                                  |
| `@lingva/electron`   | Тонкий адаптер над средой выполнения JS                                            | Скрипты preload и интерфейсы renderer в Electron                         |
| `lingva-sdk`         | Среда выполнения переводов Python (без CLI начиная с 0.1.5)                        | Серверные приложения, фоновые задачи и приложения Python                 |
| `lingva-cli`         | Отдельный установщик клиентского CLI на Rust (0.1.10)                               | Инструменты разработки Python и CI                                       |

## Рекомендуемый процесс {#recommended-flow}

1. Создайте проект Lingva, установите CLI и войдите.
2. Подключите Remote через `lingva init --mode remote --sdk <sdk>`.
3. Используйте `lingva.config.yaml` для CLI и сгенерированный адаптер для приложения.
4. Настройте SDK-ключ только для чтения и подготовьте переводы.
5. Выполните `lingva check`, затем `lingva push --invalidate`.
6. Проверьте доставку пакета в приложении и добавьте проверки типов и сборку приложения в CI.

Local остаётся запасным вариантом: `lingva check` проверяет ресурсы и контракты без публикации на платформе.

## Проверка {#verification}

```ts
import { createLingvaJsRuntime } from '@lingva/js';
import lingvaConfig from './.lingva/generated/runtime';

const lingva = createLingvaJsRuntime({
  ...lingvaConfig,
});

await lingva.loadLocale('en');

const value = await lingva.t('test.key', {
  variables: { name: 'Lingva' },
});

console.log(value);
```

## Дальнейшие шаги {#next-steps}

- [Варианты интеграции](/installation/integration-paths)
- [JavaScript](/installation/js)
- [React](/installation/react)
- [Next.js](/installation/nextjs)
- [Начальный проект React с платформой](/installation/hosted-react-starter)
- [Начальный проект Next.js](/installation/next-starter)
- [Python](/installation/python)
- [Конфигурация](/installation/configuration)
- [Список реализованных возможностей](/progress)
