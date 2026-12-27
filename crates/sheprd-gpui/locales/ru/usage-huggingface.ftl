# Использование плана Hugging Face в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-huggingface-setting-api-key = Токен доступа Hugging Face с https://huggingface.co/settings/tokens. Подойдёт классический токен на чтение; fine-grained токену нужно право Billing read. Не нужен, если `hf auth login` уже сохранил токен на хосте.
usage-huggingface-setting-cookie = Необязательно, для баланса предоплаченных кредитов. Войдите на https://huggingface.co/settings/billing под аккаунтом токена, откройте Developer Tools > Application > Cookies > https://huggingface.co и скопируйте cookie token как "token=value" (или все cookie оттуда как "name=value; name2=value2").

## Отчёт: начисления Inference Providers с начала месяца, квота ZeroGPU,
## предоплаченные кредиты и аккаунт. Имена пользователей и название плана
## PRO оставлены как их отправляет Hugging Face.

# Продукт Hugging Face для запуска моделей через провайдеров-партнёров.
usage-huggingface-inference-providers = Поставщики инференса
usage-huggingface-billable = Тарифицируемое использование
usage-huggingface-gross = Валовый расход на inference
usage-huggingface-included = Включённая сумма inference
usage-huggingface-spending-limit = Лимит расходов
usage-huggingface-requests = Запросы
# Бесплатное время GPU от Hugging Face для Spaces.
usage-huggingface-zerogpu = ZeroGPU
usage-huggingface-gpu-used = Использовано времени GPU
usage-huggingface-gpu-left = Осталось времени GPU
# $minutes — количество минут, например 10 или 2.5.
usage-huggingface-minutes = { $minutes } мин
usage-huggingface-month-spend = Inference в этом месяце
usage-huggingface-prepaid = Предоплаченные кредиты
usage-huggingface-account = Аккаунт
usage-huggingface-user = Пользователь
# Строка плана для аккаунта без PRO.
usage-huggingface-free = Бесплатный
