# Заблаговременная сборка образа песочницы проекта из его
# .herdr/sandbox/Dockerfile или dev container. $provider — имя провайдера;
# $checkout называет checkout проекта.

cloud-image-ready = Образ { $provider } готов
# $noun — ключ, называющий то, как провайдер называет свои машины;
# переводите варианты, а не ключи.
cloud-image-ready-detail = Новые { $noun ->
        [VM] виртуальные машины
        [container] контейнеры
        [sandbox] песочницы
        [sprite] спрайты
        [workspace] рабочие пространства
       *[machine] машины
    } для { $checkout } начнут с него.
cloud-image-no-recipe = Нет образа { $provider } для сборки
cloud-image-no-recipe-detail = В { $checkout } нет .herdr/sandbox/Dockerfile или dev container, из которого можно собрать.
cloud-image-failed = Не удалось собрать образ { $provider }
# $error объясняет причину.
cloud-image-failed-detail = { $checkout }: { $error }
