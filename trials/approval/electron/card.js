const form = document.querySelector('form')
let properties = {}

window.assistant.onCard(card => {
  properties = card.properties
  document.getElementById('message').textContent = card.message
  for (const [name, { title, type, default: value, minimum, maximum }] of Object.entries(properties)) {
    const label = document.createElement('label')
    const input = document.createElement('input')
    Object.assign(input, { name, value, required: true, type: type === 'integer' ? 'number' : 'text' })
    if (minimum !== undefined) input.min = minimum
    if (maximum !== undefined) input.max = maximum
    label.append(title, input)
    document.getElementById('fields').append(label)
  }
})

form.addEventListener('submit', event => {
  event.preventDefault()
  const entries = [...new FormData(form)].map(([name, value]) => [
    name,
    properties[name].type === 'integer' ? Number(value) : value,
  ])
  window.assistant.reply(Object.fromEntries(entries))
})
document.getElementById('refuse').addEventListener('click', () => window.assistant.reply(null))
