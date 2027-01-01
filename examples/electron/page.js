/* global assistant */
const messages = document.getElementById('messages')
const request = document.getElementById('request')
const card = document.getElementById('card')
const stop = document.getElementById('stop')

const element = (name, properties = {}, ...children) => {
  const own = Object.assign(document.createElement(name), properties)
  own.append(...children)
  return own
}
const say = (text, className = '') => {
  const line = element('p', { textContent: text, className })
  messages.append(line)
  line.scrollIntoView({ block: 'end' })
  return line
}

let answer = null
const steps = new Map()
assistant.onEvent(event => {
  if (event.type === 'text') {
    answer ??= say('')
    answer.textContent += event.text
    answer.scrollIntoView({ block: 'end' })
  } else if (event.type === 'started') {
    answer = null
    steps.set(event.id, say(`… ${event.title}`, 'step'))
  } else if (event.type === 'forgotten') {
    say('The start of the conversation is forgotten: the memory was full.', 'step')
  } else if (event.type === 'online') {
    say(`Online model: ${event.model}, ${event.address}`, 'step')
  } else {
    const line = steps.get(event.id)
    if (line) line.textContent = line.textContent.replace('…', event.isDone ? '✓' : '✗')
  }
})

const showCard = (children, read) => {
  const refuse = element('button', { type: 'button', textContent: 'Refuse' })
  refuse.addEventListener('click', () => assistant.reply(null))
  card.replaceChildren(...children, element('button', { textContent: 'Accept' }), refuse)
  card.onsubmit = event => {
    event.preventDefault()
    assistant.reply(read(new FormData(card)))
  }
  card.hidden = false
  card.querySelector('input, select, button').focus()
}

const inputOf = ({ name, value, schema }) => {
  if (typeof value === 'boolean') return element('input', { name, type: 'checkbox', checked: value })
  if (schema.enum) {
    const choices = schema.enum.map(choice => element('option', { value: choice, textContent: choice }))
    return Object.assign(element('select', { name }, ...choices), { value })
  }
  const isNumber = typeof value === 'number'
  const input = element('input', { name, value, required: true, type: isNumber ? 'number' : 'text' })
  if (isNumber && schema.type !== 'integer') input.step = 'any'
  if (schema.minimum !== undefined) input.min = schema.minimum
  if (schema.maximum !== undefined) input.max = schema.maximum
  return input
}

assistant.onApproval(({ action, effect, isFinal, lines, fields }) => {
  const warnings = [effect, isFinal ? 'Nothing can undo this.' : ''].filter(Boolean)
  showCard(
    [
      element('strong', { textContent: action }),
      ...warnings.map(text => element('span', { className: 'danger', textContent: text })),
      ...lines.map(({ label, value }) => element('span', { textContent: `${label}: ${value}` })),
      ...fields.map(field => element('label', {}, field.label, inputOf(field))),
    ],
    form =>
      Object.fromEntries(
        fields.map(({ name, value }) => {
          if (typeof value === 'boolean') return [name, form.has(name)]
          return [name, typeof value === 'number' ? Number(form.get(name)) : form.get(name)]
        }),
      ),
  )
})

const answerOf = ({ choices, isMultiple }, index) => {
  const name = `answer-${index}`
  if (!choices.length) return element('input', { name, required: true })
  const options = choices.map(choice => element('option', { value: choice, textContent: choice }))
  return element('select', { name, multiple: isMultiple, required: true }, ...options)
}

assistant.onQuestions(questions =>
  showCard(
    questions.map((own, index) => element('label', {}, own.question, answerOf(own, index))),
    form => questions.map((_, index) => form.getAll(`answer-${index}`)),
  ),
)
assistant.onCloseCard(() => {
  card.hidden = true
})

const setBusy = isBusy => {
  request.querySelector('button').hidden = isBusy
  stop.hidden = !isBusy
}
stop.addEventListener('click', () => assistant.stop())
request.addEventListener('submit', async event => {
  event.preventDefault()
  const text = request.elements.text.value.trim()
  if (!text || !stop.hidden) return
  request.reset()
  say(text, 'person')
  answer = null
  setBusy(true)
  try {
    const end = await assistant.ask(text)
    if (end !== 'done') say(end === 'stopped' ? 'Stopped.' : 'This request needs too many steps.', 'step')
  } catch (error) {
    say(error.message, 'danger')
  }
  setBusy(false)
})

const opened = ({ missing }) => {
  document.body.dataset.ready = String(!missing.length)
  if (!missing.length) return say('Ready.', 'step')
  const list = missing.map(model => `${model.name} — ${model.license}, ${(model.bytes / 1e9).toFixed(2)} GB`)
  const button = element('button', { textContent: `Download:\n${list.join('\n')}` })
  button.addEventListener('click', () => {
    button.disabled = true
    assistant.download().then(opened, error => say(error.message, 'danger'))
  })
  messages.append(button)
}
const progress = say('Opening…', 'step')
assistant.onProgress(({ id, present, bytes }) => {
  progress.textContent = `${id}: ${Math.floor((present / bytes) * 100)} %`
})
assistant.open().then(opened, error => say(error.message, 'danger'))
