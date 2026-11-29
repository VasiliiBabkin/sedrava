# Sedrava 0.12.0-alpha.5 · платформа A43

Экспериментальная alpha для Linux x86-64 GNU (Ubuntu 24.04). SedravaSQL 0.1.0-alpha.2 и NativeLog 0.0.2 не изменились. [Декларация «Описал — получил»](DECLARATION.ru.md).

## Установка

Скачайте архив sedrava-platform-0.12.0-alpha.5-sql-0.1.0-alpha.2-linux-x86_64.tar.gz, install_platform_a43.sh и SHA256SUMS со страницы выпуска. Сверьте SHA-256 архива и установщика с опубликованными значениями из доверенного источника. Не используйте непроверенные архивы.

~~~sh
sha256sum -c SHA256SUMS
ARCHIVE=sedrava-platform-0.12.0-alpha.5-sql-0.1.0-alpha.2-linux-x86_64.tar.gz
HASH=$(sha256sum "$ARCHIVE" | cut -d ' ' -f 1)
sh install_platform_a43.sh "$ARCHIVE" "$HASH" "$HOME/sedrava-alpha5"
export PATH="$HOME/sedrava-alpha5/bin:$PATH"
sedrava --version
~~~

Для полной команды sha256sum -c скачайте все файлы, перечисленные в SHA256SUMS. Установка без sudo и Python/Rust, в новый каталог, существующий не перезаписывается. Контрольные суммы не являются цифровой подписью.

## Пример из комплекта

~~~sh
cp -r "$HOME/sedrava-alpha5/examples/service_crud" "$HOME/service-demo-alpha5"
cd "$HOME/service-demo-alpha5"
sedrava test
sedrava build
sedrava package --output "$HOME/service-demo-alpha5-package"
sedrava project verify-package "$HOME/service-demo-alpha5-package"
~~~

Здесь domain.sdr — единственное описание предметной области, sedrava-project.json — манифест. Генерируемые app.sdr, api.sdr, migrations.json и UI доступны для просмотра в build/<sha256>. Старый sedrava new NAME пока создаёт проект формата 1; не смешивайте форматы.

### Локальный сервер с отдельной тестовой БД

Для подготовки ключа воспользуйтесь OpenSSL (не зависимость runtime). Команды Bash; вводимый секрет не помещается в исходники. Используйте новый каталог, не существующую БД.

~~~sh
DATA="$HOME/service-demo-alpha5-data"
mkdir -m 700 "$DATA" || exit 1
umask 077
KEY=$(openssl rand -hex 32)
HASH=$(printf '%s' "$KEY" | sha256sum | cut -d ' ' -f 1)
printf '[{"id":"writer","sha256":"%s","role":"write"}]\n' "$HASH" > "$DATA/auth.json"
printf 'Ключ входа: %s\n' "$KEY"
unset KEY HASH
sedrava migrate --data "$DATA" --trusted --apply
sedrava serve --data "$DATA" --trusted --auth-file "$DATA/auth.json" --allow-write --port 8080
~~~

Откройте http://127.0.0.1:8080 на том же компьютере, войдите ключом. Справочники загружаются при открытии. Оставьте новые ID пустыми, создайте заказчика, объект, оборудование и заявку; введите дату YYYY-MM-DD. Выберите заявку: история и итоги загрузятся автоматически. Запишите работу, укажите комментарий, минуты и стоимость. После подтверждения ревизия обновится автоматически при неизменном черновике. Для редактирования обычного справочника выберите строку и сохраните новые значения. Для удаления выберите строку отдельно и подтвердите: сервер отклонит удаление при наличии зависимостей. Не пытайтесь удалять заявки: они имеют workflow. При конфликте обновите список и выберите запись заново.

## Границы

Не открывать порт наружу и не использовать реальные ценные данные. Нет промышленной многопользовательской эксплуатации. Базы A33–A37 несовместимы с семантической историей A38; перенос не реализован. Не удалять существующие данные. Формат 1 сохраняется; новый формат 2 не является Android-генератором. Проверки на Ubuntu x86-64, другие платформы не квалифицированы. История сортируется по ID, а не дате. Дата остаётся ручной; пагинация, начальные чтения и новые ID автоматизированы. Нет общего переноса существующих схем; включение editable/deletable требует новой БД. Удаление логическое, не физическое стирание. [Контракт A43](INTEGRATED_CRUD_A43.ru.md). [Контракт A37](SERVICE_DOMAIN_A37.ru.md) · [Ревизия A38](QUALIFICATION_A38.ru.md).

## Выпуск подтверждён

29 ноября 2026 года опубликован Sedrava 0.12.0-alpha.5, точный тег 261cc19f60eb049825e9ab51621fcf9dff20628f. [Загрузки](https://sedrava.virtreal.ru/downloads/0.12.0-alpha.5/) · [GitHub](https://github.com/VasiliiBabkin/sedrava/releases/tag/v0.12.0-alpha.5) · [Forgejo run 8](https://git.virtreal.ru/kontinentus/sedrava-ci/actions/runs/8) — SUCCESS. Архив 6190026 байт, SHA-256 3f58725d3676d3ea9aa4c68fcdf6e5507d2107a2cd5e1d675baf84fd4ccc8090.

96 Rust-тестов, семь alpha gates, регрессия A16–A43, учебные примеры, интегрированное приложение: 57 direct HTTP и 24 Chromium POST — PASS. Установка трёх CLI без Python/Rust на PATH и шесть негативных случаев установщика — PASS. Детерминированная упаковка, 23 страницы сайта, 596 внутренних ссылок, 9 файлов загрузки через HTTPS, сохранены 31 предыдущий файл. Доказательства: evidence/a43-release-2026-11-29. Документационное дополнение после выпуска: тег и архив не изменяются.
