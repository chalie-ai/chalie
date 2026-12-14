import { ApiClient } from '../services/ApiClient';
import { getHost } from '../config/host';

export const api: ApiClient = new ApiClient(getHost);