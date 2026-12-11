export interface GoogleAccount {
  id: string;
  email: string;
  name: string | null;
  picture: string | null;
  color: string;
  scopes: string[];
  connectedAt: string;
}

export interface MailSummary {
  id: string;
  threadId: string;
  messageIdHeader: string;
  accountId: string;
  accountEmail: string;
  accountColor: string;
  subject: string;
  from: string;
  to: string;
  date: number;
  snippet: string;
  unread: boolean;
}

export interface MailThread {
  id: string;
  accountId: string;
  messages: (MailSummary & {
    replyTo: string;
    body: string;
    attachments: { filename: string; size: number }[];
  })[];
}

export interface MailPage {
  messages: MailSummary[];
  errors: { accountId: string; message: string }[];
  nextPageTokens: Record<string, string>;
}

export interface MailAttachment {
  filename: string;
  size: number;
  data: string;
}

export interface OutgoingMail {
  accountId: string;
  to: string;
  subject: string;
  body: string;
  html?: string;
  attachments?: MailAttachment[];
  threadId?: string;
  inReplyTo?: string;
}
