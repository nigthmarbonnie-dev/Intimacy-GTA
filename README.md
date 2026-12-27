# Intimacy, бета 0.1

Бесплатный мод **18+** для GTA VI, запущенной через VODKA. С ним можно знакомиться с девушками на улице, в клубах и через телефон в игре, гулять с ними, обниматься и танцевать. Есть откровенные сцены между взрослыми персонажами, поэтому мод только для совершеннолетних.

Это первая бета. Новости и следующие версии: [Telegram-канал Intimacy Project](https://t.me/Intimacy_GTA).

**[Скачать бету 0.1](../../releases/tag/beta-0.1)**

![Объятие на пляже на закате](docs/img/1.jpg)

| Танец | Встреча | Прогулка |
|---|---|---|
| ![Танец у розовой витрины](docs/img/2.jpg) | ![Встреча на пляже](docs/img/3.jpg) | ![Прогулка по пляжу](docs/img/4.jpg) |

Кадры сняты в самой игре. Внешность героини на них из отдельного мода Protagonist Swap, в архив он не входит.

## Откуда взят мод

Intimacy сделан на основе **[VISF](https://github.com/fxceless/VISF)**, автор **fxceless**. Анимации и загрузчик `xinput1_4.dll` взяты из официального релиза VISF без изменений. Это неофициальная изменённая сборка: автор VISF к ней отношения не имеет, об ошибках этой версии ему не пишите.

Что изменено: [CHANGES-RU.txt](CHANGES-RU.txt).

## Как проверить, что вирусов нет

- **Весь код мода открыт** и лежит в этом репозитории. Его может прочитать любой.
- **Мод можно собрать самому** из этого кода, как это сделать, написано в [BUILDING.txt](BUILDING.txt). Готовый файл может не совпасть с нашим байт в байт: это зависит от компьютера и версии компилятора.
- **Контрольная сумма архива** (SHA-256), чтобы убедиться, что файл не подменили:

  ```
  9D4E42A6D93A85C49FB56F1D7491A9D1C9602658BA5C99D7AA3B20A2D032059D
  ```

  Проверить в PowerShell: `Get-FileHash Intimacy-Beta-0.1-VODKA.zip`

Антивирус может насторожиться: `xinput1_4.dll` подгружает мод в игру, так устроены многие моды. Отключать защиту целиком не нужно.

## Установка

1. Закрой игру и лаунчер VODKA.
2. Распакуй архив и скопируй всё из папки `COPY-TO-VODKA` туда, где лежит `vodka.exe`.
3. Запусти игру и включи мод: Пауза → Mod Settings → Intimacy → Intimacy Framework.

Нужны Windows 10 или 11 и версия игры 1.0.2.1. Самой игры и её файлов здесь нет. Подробно, вместе с управлением и удалением: [README-RU.txt](README-RU.txt).

## Лицензия

[GPL-3.0-or-later](LICENSE), как и у VISF. Без гарантий, на свой страх и риск. Исходное описание VISF: [docs/README-VISF.md](docs/README-VISF.md).

---

**English.** Intimacy beta 0.1 is a free, unofficial 18+ mod for GTA VI running through VODKA, a modified build of [VISF](https://github.com/fxceless/VISF) by fxceless (not made, endorsed or supported by the original author). The full source is in this repository, the ready archive is in [Releases](../../releases). No game files are included.
