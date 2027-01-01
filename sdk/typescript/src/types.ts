/** A value of an action, as JSON. */
export type Json = string | number | boolean | null | Json[] | { [name: string]: Json }
export type Values = { [name: string]: Json }

/** The same text in each language. */
export type Translated = { en: string; fr: string }

/** What the assistant can do in the application. */
export type Action = {
  id: string
  title: string
  about?: string
  /** `write` asks for the approval of the person. */
  operation: 'read' | 'write'
  /** JSON Schema of the values. */
  input?: { [name: string]: unknown }
  /** Always asks for approval, whatever the settings. */
  danger?: { effect: string; isFinal?: boolean }
}

/** Words and sentences of the persons, for each action. They improve the search a lot. */
export type VocabularyEntry = { purpose?: string; words?: string[]; phrases?: string[] }

export type Application = {
  name: string
  purpose?: Translated
  actions?: Action[]
  vocabulary?: { [language: string]: { [action: string]: VocabularyEntry } }
  /** Types that the person names: the assistant finds them with this read action. */
  records?: { label: Translated; action: string; key: string }[]
  documents?: { title: string; text: string }[]
}

/** What the person reads before a change. */
export type Approval = {
  id: string
  action: string
  effect: string
  isFinal: boolean
  /** Already made once for the same request: only a person can want it again. */
  isRepeated: boolean
  /** Values to read. */
  lines: { label: string; value: string }[]
  /** Values that the person can correct. */
  fields: { name: string; label: string; value: Json; schema: { [name: string]: unknown } }[]
}

/** Without choices, the person writes. With `isMultiple`, they can take several choices. */
export type Question = { question: string; choices: string[]; isMultiple: boolean }

export type Model = {
  id: string
  role: 'conversation' | 'meaning' | 'ranking'
  name: string
  publisher: string
  license: string
  bytes: number
  isPresent: boolean
  isChosen: boolean
  /** Service that receives the conversation. Absent: the model is on the computer. */
  online?: string
}

/** What the person must know before they agree to use an online model. */
export type OnlineWarning = {
  address: string
  model: string
  text: string
  /** A key is already in the protected storage of the system. */
  hasKey: boolean
}

/** A conversation that the person keeps on this computer. `changed`: date and time, ISO 8601. */
export type Conversation = { id: string; title: string; changed: string }

export type Progress = { id: string; present: number; bytes: number }

export type AssistantEvent =
  /** A former request, while a kept conversation opens again. */
  | { type: 'person'; text: string }
  | { type: 'text'; text: string }
  | { type: 'started'; id: string; title: string; isChange: boolean; action?: string; values?: Json }
  | { type: 'ended'; id: string; isDone: boolean }
  /** The memory was full: this number of old messages is forgotten. Tell the person. */
  | { type: 'forgotten'; count: number }
  /** The last answer is not in the file of the conversation. Tell the person. */
  | { type: 'notKept'; reason: string }
  /** The conversation leaves the computer for this request. Always show it. */
  | { type: 'online'; address: string; model: string }

export type McpServer =
  | { name: string; command: string; args?: string[]; env?: { [name: string]: string } }
  | { name: string; url: string; headers?: { [name: string]: string } }

export type CommonOptions = {
  application: Application
  /** Executes an action with the rights of the person. An exception is told to the assistant. */
  run: (action: string, values: Values) => Promise<Json> | Json
  /** Shows the card. `null` refuses; the corrected values accept. An exception refuses. */
  approve: (approval: Approval, signal: AbortSignal) => Promise<Values | null>
  /** Asks the person, in one form. Gives the answers to each question, in the same order. `null` if they close it. */
  ask: (questions: Question[], signal: AbortSignal) => Promise<string[][] | null>
  onEvent?: (event: AssistantEvent) => void
  /** Receives the exception of a card or a question. The answer is then no. */
  onError?: (error: unknown) => void
  onProgress?: (progress: Progress) => void
}

export type Options = CommonOptions & {
  /** Path of the `local-assistant` program. */
  program: string
  /** Settings of the application. `locked` prevents the person from changing some. */
  settings?: { [name: string]: unknown }
  mcpServers?: McpServer[]
}

/** A page gives no setting and no MCP server: the person who starts the service chooses. */
export type PageOptions = CommonOptions & {
  /** `PORT.TOKEN`. By default, the link that the person opened. */
  link?: string
}
